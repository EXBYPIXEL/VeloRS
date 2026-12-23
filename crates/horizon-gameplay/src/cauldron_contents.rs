//! Validation of a fluid capability against the registered block state range.
//!
//! Bedrock live path: `server.rs::plan_cauldron` (reached
//! from `try_cauldron` only when both cauldron state keys
//! are present and `cauldron_liquid` decodes; `plan_cauldron`
//! returns before calling this module when no item is held,
//! and only its bucket -- including powder-snow bucket --
//! and glass/water-bottle arms can plan a change, so
//! dye/potion/tip/wash stay unreachable until a persisted
//! sidecar exists and this module does not make full
//! Bedrock cauldron contents live) derives the
//! `fill_level` values registered for
//! `minecraft:cauldron` from the Bedrock registry and passes them
//! to [`bedrock_max_level`]. The returned maximum is the output
//! effect: it replaces the hardcoded full-level check, a
//! current or resulting level above that maximum plans
//! nothing (no block write, inventory change, or plugin
//! event; a negative current level is rejected separately
//! by `CauldronState::from_bedrock_states`, not here), and an
//! invalid registered scale disables the interaction instead of
//! writing an unrepresentable state. The caller decodes the
//! string `cauldron_liquid` state (`water`/`lava`/
//! `powder_snow`) to the state machine's code and writes it
//! back as a string, resolving the result with
//! `runtime_id_strict` before any plugin gate or broadcast,
//! so a planned fill actually reaches the wire instead of
//! falling back to the default empty cauldron. The
//! Java-shaped registry
//! adapter (`resolve_levels` over `horizon_world::BlockRegistry`)
//! was deleted as the duplicate/dead entry point: the Bedrock
//! server registry is not that type, so the values core below is
//! the single implementation of registered-scale validation.
//! Horizon's generic capability parameters (block/fluid names, a
//! caller-chosen total, and the no-level-property Java lava
//! cauldron) are likewise collapsed away: the sole Bedrock
//! caller fixes all of them (`minecraft:cauldron`, a whitelisted
//! `cauldron_liquid`, always a `fill_level` property), so
//! keeping them only preserved unreachable validation branches
//! and error strings the caller discards. The generic scale
//! acceptance is collapsed the same way: Horizon's core also
//! resolved Java's 1..=3 layered scale and any contiguous scale
//! whose level count divided a caller-chosen mB capacity, but
//! the Bedrock wrapper rejected every scale except exactly
//! 0..=6, so those branches only decided which `None` to
//! return and could never change the output. What remains is
//! Horizon's validation core itself — canonical integer levels
//! forming exactly the registered scale — harmonized to the
//! one Bedrock block that actually calls it.
//! Scope limit, stated plainly: the 0..=6 state transitions
//! themselves live in `src/block_tick.rs` (`CauldronState`,
//! now wired into `plan_cauldron` for the bucket/bottle arms
//! above, despite that file's older not-wired comment); the
//! exact blocker for the rest is persistence, not this
//! validation: dye/potion/tip/wash need a sidecar keyed by
//! position holding DyedWater/Potion, which Bedrock block
//! states cannot encode (`to_bedrock_states` returns `None`
//! there), so those arms stay unreachable. This module owns
//! [`BEDROCK_MAX_LEVEL`]
//! and validating the registered scale those transitions
//! write against, returning that maximum or nothing.
//! `block_tick::CAULDRON_MAX_LEVEL` is an alias of
//! [`BEDROCK_MAX_LEVEL`], not a second literal, so the
//! transitions and this validation cannot drift to
//! different maxima. (Grep honesty: dripstone filling in
//! `horizon-world`'s speleothem module and cauldron
//! placement in `src/structures.rs` still restate the
//! literal 6 for their own paths; they are not a second
//! scale-validation implementation, but they do not
//! consume this constant either, so "single owner" covers
//! the interaction validation plus `block_tick`
//! transitions, not every literal 6 in the tree.) One
//! harmonization from the Horizon original: `powder_snow` is
//! accepted (Horizon's vanilla contents are water/lava only)
//! because Bedrock's `cauldron_liquid` state registers it
//! alongside `water`/`lava`. No mB capacity is modelled: the
//! sole caller writes whole levels (bucket = 6, bottle = 2)
//! and never converts through a fluid amount, so Horizon's
//! capacity-divisibility check had no Bedrock output to guard.
//!
//! Visibility audit (grep over `src/` + `crates/`): this
//! module has exactly two `pub` surfaces and neither is
//! vendored-only, so neither can be demoted to `pub(crate)`
//! without breaking compilation -- both callers are in the
//! separate root crate. [`bedrock_max_level`] is called in
//! production by `src/server.rs::plan_cauldron` (reached
//! from `try_cauldron` on bucket/bottle cauldron
//! interactions), and [`BEDROCK_MAX_LEVEL`] is consumed in
//! production as `src/block_tick.rs::CAULDRON_MAX_LEVEL`,
//! the alias the `CauldronState` transitions clamp/write
//! against. Everything else (`is_bedrock_fill_scale`,
//! `level_mask_chunk`, `level_bit`,
//! `LEVEL_COUNT`, `FULL_LEVEL_MASK`,
//! `INVALID_LEVEL_BIT`, `LEVEL_BIT_TABLE`) is
//! already private; no no-production-caller `pub`
//! surface remains to demote.

/// Maximum Bedrock `fill_level` (0 = empty). This module is
/// the single owner of the value: [`bedrock_max_level`]
/// returns it only after validating the registered scale,
/// and state-transition code should consume this constant
/// rather than restating the literal.
pub const BEDROCK_MAX_LEVEL: u32 = 6;

// The scale check below keeps one mask bit per level plus
// an invalid sentinel bit in a `u8` (bits
// `0..=BEDROCK_MAX_LEVEL` and bit `BEDROCK_MAX_LEVEL + 1`),
// matches each level as a single ASCII digit, and
// `block_tick` consumes this constant `as i32`. Guard all
// of that at compile time: raising the single-owner
// constant past 6 (which also keeps it a single digit and
// inside the `i32` cast) must fail the build and force
// the mask/shift to be revisited, not silently overflow
// the `u8` sentinel shift or reject every two-digit
// level -- which would disable cauldron interactions
// with no error.
const _: () = assert!(
    BEDROCK_MAX_LEVEL <= 6,
    "BEDROCK_MAX_LEVEL must leave room for the u8 invalid sentinel bit"
);

/// Maximum Bedrock `fill_level` for `fluid`, validated against
/// the values `fill_level` actually takes on
/// `minecraft:cauldron`. `None` unless the registered scale is
/// exactly the Bedrock 0..=6 range (0 = empty): the caller's
/// state machine fills a bucket to 6 and a bottle by 2, so any
/// other scale (1..=6 with no empty state, 0..=3, 0..=12,
/// gapped, non-canonical, ...) would make the returned maximum
/// disagree with the levels actually written. `fluid` must also be exactly
/// one of the values the Bedrock `cauldron_liquid` state can
/// actually hold (`water`, `lava`, or `powder_snow`): those
/// bare strings are the registered state values and the only
/// spellings the sole caller passes. A namespaced
/// `minecraft:water` is a fluid-registry id, not a state value
/// this block can hold, and any other name (e.g. `milk`) is
/// likewise unrepresentable, so validating a level scale for
/// either would let a caller plan a write the block state
/// cannot express.
#[inline]
pub fn bedrock_max_level(fill_level_values: &[&str], fluid: &str) -> Option<u32> {
    // Match the spellings directly and return early on
    // a miss: the three registered spellings have
    // distinct lengths (`lava` 4, `water` 5,
    // `powder_snow` 11), so the compiler dispatches on
    // the length already in the `&str` fat pointer and
    // branches straight on the one candidate's full
    // comparison -- a same-length near-miss (`watex`,
    // `powder_snox`) rejects exactly as a hand-written
    // length dispatch did, but without materialising a
    // `fluid_ok` bool first (the dispatch form paid a
    // setne/test pair to turn each comparison back
    // into a branch on every interaction). The scale
    // scan below still runs only for a registered
    // fluid, and its verdict alone decides the result.
    if !matches!(fluid, "lava" | "water" | "powder_snow") {
        return None;
    }
    is_bedrock_fill_scale(fill_level_values)
        .then_some(BEDROCK_MAX_LEVEL)
}

/// Values-based core (Horizon's registered-scale validation,
/// harmonized): true exactly when the values `fill_level`
/// takes on `minecraft:cauldron`, in any order, are the
/// canonical spellings of 0..=[`BEDROCK_MAX_LEVEL`] and
/// nothing else; duplicates are ignored, so a source that
/// repeats a value per block state needs no
/// pre-deduplication. Private: [`bedrock_max_level`] is the
/// sole entry point, so no second (Java-shaped) validation
/// path can drift from it. `#[inline]` so the cross-crate
/// `#[inline]` caller can inline the whole validation at
/// its call site instead of paying a call into this crate
/// on every interaction.
#[inline]
fn is_bedrock_fill_scale(values: &[&str]) -> bool {
    // Exact registered shape, unrolled: one entry per
    // block state is 3 liquids x 7 levels = 21 entries,
    // which is what the sole caller passes on every
    // interaction. This is not the canonical-ordering
    // pre-scan rejected below: it assumes nothing about
    // order or content, decides in the same single pass
    // (every entry ORed into the mask, sentinel
    // included, so an invalid entry at any position
    // rejects exactly as in the general scan), and
    // never re-reads an entry. The arity is only an
    // unroll width -- any 21-entry slice gets the
    // general scan's verdict -- and every other length
    // falls through to that scan unchanged. The
    // sentinel is tested after each group of
    // `BEDROCK_MAX_LEVEL + 1` entries, the general
    // scan's chunk cadence, so a corrupt 21-entry
    // scale also exits within the group holding its
    // first invalid entry instead of ORing all 21
    // entries before rejecting; a valid scale pays
    // only the two extra sentinel tests, and no entry
    // is skipped before its group's test. The groups
    // are zero-copy views into the caller's slice
    // (`as_chunks`, the same split the general scan
    // below uses, destructured by pattern), not
    // temporary arrays rebuilt from 21 copied
    // `&str`s; the pattern cannot fail at this length
    // (21 entries are exactly three chunks with no
    // tail), and rejects (never panic, never accept)
    // if it somehow did. This replaced a `split_at`
    // plus a length-checked array conversion per
    // group -- the dead conversion branch the general
    // scan already dropped -- with, in an isolated
    // `rustc -O` harness, identical asm
    // instruction/branch counts (197/45) and identical
    // verdicts over randomized scales of every length
    // 0..=30, so no speed gain is claimed beyond
    // removing that branch from the source.
    if values.len() == 3 * LEVEL_COUNT {
        let (chunks, _) = values.as_chunks::<LEVEL_COUNT>();
        let [first, second, third] = chunks else {
            return false;
        };
        let mut seen = level_mask_chunk(first);
        if seen & INVALID_LEVEL_BIT != 0 {
            return false;
        }
        seen |= level_mask_chunk(second);
        if seen & INVALID_LEVEL_BIT != 0 {
            return false;
        }
        seen |= level_mask_chunk(third);
        return seen == FULL_LEVEL_MASK;
    }
    // Fewer entries than levels can never cover the scale,
    // however distinct they are; reject without scanning
    // (an empty slice included).
    if values.len() <= BEDROCK_MAX_LEVEL as usize {
        return false;
    }
    // Allocation-free single-pass scan: the caller passes one
    // value per registered block state (duplicates
    // included) on every cauldron interaction, so
    // collecting and sorting a Vec per interaction is
    // wasted work; a `u8` bitmask over the Bedrock levels
    // plus the invalid sentinel bit is the whole state.
    // Each entry is one [`level_bit`] computation and one OR
    // -- no `Option` or per-entry branch on
    // validity: a value outside the scale sets the
    // sentinel instead of a level bit. `as_chunks`
    // splits the slice into full chunks plus the short
    // tail in one step and every full chunk goes
    // through the same unrolled [`level_mask_chunk`]
    // as the 21-entry path, so the compiler knows
    // every full chunk holds exactly [`LEVEL_COUNT`]
    // entries and emits no per-entry chunk-length
    // check inside it; only the tail is scanned entry
    // by entry. (This replaced a `split_at` +
    // length-checked array conversion per chunk: in
    // an isolated `rustc -O` harness the general scan
    // alone went from 122 to 113 instructions with
    // the same branch count and identical verdicts
    // over randomized scales of every length 0..=30,
    // because the per-chunk re-splitting and
    // conversion checks are gone.) The sentinel is
    // tested once per full chunk rather than per
    // entry, so a corrupt scale still rejects early
    // (within its first chunk) without paying a
    // branch for every duplicate, and scanning cannot
    // stop at a full mask: a later invalid or
    // above-maximum value must reject the scale
    // exactly as one before it does. No separate
    // sentinel test follows the tail: the sentinel
    // bit is disjoint from [`FULL_LEVEL_MASK`], so
    // the final equality already rejects a tail
    // entry that set it. There is
    // deliberately no canonical-ordering pre-scan: it
    // only paid off when
    // the registered chunks matched exactly, and on a
    // late deviation (an invalid entry near the end of
    // the 21-entry registered shape) it compared almost
    // every entry as a string and then this scan re-read
    // all of them -- double work for the same verdict.
    // One table bit per entry decides every shape.
    let (chunks, tail) = values.as_chunks::<LEVEL_COUNT>();
    let mut seen = 0u8;
    for chunk in chunks {
        seen |= level_mask_chunk(chunk);
        if seen & INVALID_LEVEL_BIT != 0 {
            return false;
        }
    }
    for value in tail {
        seen |= level_bit(value);
    }
    // Every level 0..=BEDROCK_MAX_LEVEL registered at
    // least once (the empty state included) and
    // nothing outside that range anywhere in the
    // slice: an outside value in a full chunk rejects
    // at that chunk's sentinel test, and one in the
    // tail leaves the sentinel bit set, which this
    // equality rejects because the sentinel is
    // disjoint from the full mask.
    seen == FULL_LEVEL_MASK
}

/// Sentinel bit set by any value outside the scale; the
/// bit above the maximum level, derived from the
/// single-owner maximum so the two cannot drift (the
/// compile-time assert above keeps it inside the `u8`).
const INVALID_LEVEL_BIT: u8 = 1u8 << (BEDROCK_MAX_LEVEL + 1);

/// Every level bit set: the mask [`is_bedrock_fill_scale`]
/// must reach, derived from the sentinel so the two
/// cannot drift to different scales.
const FULL_LEVEL_MASK: u8 = INVALID_LEVEL_BIT - 1;

/// Number of levels in the scale, empty included: the
/// chunk width both scans unroll over, derived from the
/// single-owner maximum so the two cannot drift.
const LEVEL_COUNT: usize = BEDROCK_MAX_LEVEL as usize + 1;

/// Mask bits for one full chunk of [`LEVEL_COUNT`]
/// registered values: every entry's [`level_bit`] ORed
/// together, sentinel included, so an invalid entry
/// anywhere in the chunk sets [`INVALID_LEVEL_BIT`]
/// exactly as the entry-by-entry scan would. Shared by
/// the 21-entry unroll and the general scan's full
/// chunks so the two cannot drift. The seven indices
/// assume the compile-time-guarded maximum: shrinking
/// [`BEDROCK_MAX_LEVEL`] makes an index out of bounds
/// at compile time and raising it trips the assert
/// above, so the unroll width cannot silently disagree
/// with the scale.
#[inline]
fn level_mask_chunk(chunk: &[&str; LEVEL_COUNT]) -> u8 {
    level_bit(chunk[0])
        | level_bit(chunk[1])
        | level_bit(chunk[2])
        | level_bit(chunk[3])
        | level_bit(chunk[4])
        | level_bit(chunk[5])
        | level_bit(chunk[6])
}

/// Mask bit for one registered `fill_level` value: its
/// level bit, or [`INVALID_LEVEL_BIT`] for anything
/// outside the scale. Canonical decimal only, and the
/// maximum is a single digit (compile-time assert
/// above), so the accept set is exactly one ASCII digit
/// at or below it: empty, signed, spaced, leading-zero,
/// and multi-digit spellings (canonical ones name a
/// level above the maximum; the rest are non-canonical)
/// all reject on length alone, with no per-value scan,
/// fold, or allocation -- including a corrupt over-long
/// digit string. A non-single-byte value substitutes
/// byte 0, whose table entry is the sentinel, so the
/// length test folds into the same lookup as a lone
/// byte. The lookup itself is one load from
/// [`LEVEL_BIT_TABLE`]: measured against the previous
/// branchless subtract/clamp/shift arithmetic in an
/// isolated harness (same chunk structure, only this
/// function changed), the table took the valid
/// 21-entry registered shape from ~26.5 to ~17.0
/// ns/op (min of interleaved rounds) and the
/// corrupt-first-entry shape from ~9.8 to ~7.3 ns/op,
/// with identical verdicts over an exhaustive
/// single-byte sweep plus randomized scales of every
/// length 0..=30 -- the variable shift and clamp were
/// the per-entry cost, and the 256-byte table stays in
/// L1 across interactions. Exhaustively pinned for
/// every ASCII byte by the tests.
#[inline]
fn level_bit(value: &str) -> u8 {
    let bytes = value.as_bytes();
    let byte = if bytes.len() == 1 { bytes[0] } else { 0 };
    LEVEL_BIT_TABLE[byte as usize]
}

/// [`level_bit`] for every possible substituted byte:
/// the level bit at each level digit `b'0'`..=
/// `b'0' + BEDROCK_MAX_LEVEL`, the sentinel everywhere
/// else (byte 0 included, which is what non-single-byte
/// values substitute). Derived from the single-owner
/// maximum and sentinel at compile time so the table
/// cannot drift from the scale; the compile-time assert
/// above keeps the digit range single-byte and the
/// level bits inside the `u8`.
const LEVEL_BIT_TABLE: [u8; 256] = {
    let mut table = [INVALID_LEVEL_BIT; 256];
    let mut level = 0;
    while level <= BEDROCK_MAX_LEVEL {
        table[(b'0' + level as u8) as usize] = 1u8 << level;
        level += 1;
    }
    table
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_max_level_validates_registered_scale() {
        let values = ["0", "1", "2", "3", "4", "5", "6"];
        assert_eq!(BEDROCK_MAX_LEVEL, 6);
        assert_eq!(
            bedrock_max_level(&values, "water"),
            Some(BEDROCK_MAX_LEVEL)
        );
        assert_eq!(bedrock_max_level(&values, "lava"), Some(6));
        assert_eq!(bedrock_max_level(&values, "powder_snow"), Some(6));
        // Gapped scale / blank fluid: interaction must not plan.
        assert_eq!(bedrock_max_level(&["0", "2", "6"], "water"), None);
        assert_eq!(bedrock_max_level(&values, ""), None);
        // Fluids `cauldron_liquid` cannot hold must not plan,
        // even on the valid scale.
        for fluid in [
            "milk",
            "minecraft:milk",
            "Water",
            "powder snow",
            // Only the bare registered spellings name a
            // `cauldron_liquid` value; a namespaced fluid id
            // is not a state value the block can hold.
            "minecraft:water",
            "minecraft:powder_snow",
            "other:water",
            "minecraft:minecraft:water",
            "minecraft: water",
            "water ",
        ] {
            assert_eq!(
                bedrock_max_level(&values, fluid),
                None,
                "fluid {fluid:?} must be rejected"
            );
        }
        assert_eq!(bedrock_max_level(&[], "water"), None);
        // Registry order/duplicates (one entry per block state)
        // still resolve; a non-canonical spelling or an extra
        // level above the Bedrock scale must not.
        assert_eq!(
            bedrock_max_level(
                &["6", "0", "3", "3", "1", "5", "2", "4", "6"],
                "water"
            ),
            Some(6)
        );
        assert_eq!(
            bedrock_max_level(
                &["0", "1", "2", "3", "4", "5", "06"],
                "water"
            ),
            None
        );
        assert_eq!(
            bedrock_max_level(
                &["0", "1", "2", "3", "4", "5", "6", "7"],
                "water"
            ),
            None
        );
        // Contiguous scales that are not Bedrock's 0..=6 must
        // not plan either: 1..=6 has no empty state,
        // and 0..=3 / 0..=5 / 0..=12 disagree with the bucket=6,
        // bottle=2 levels the caller writes.
        assert_eq!(
            bedrock_max_level(&["1", "2", "3", "4", "5", "6"], "water"),
            None
        );
        assert_eq!(bedrock_max_level(&["0", "1", "2", "3"], "water"), None);
        assert_eq!(
            bedrock_max_level(&["0", "1", "2", "3", "4", "5"], "water"),
            None
        );
        assert_eq!(
            bedrock_max_level(
                &["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"],
                "water"
            ),
            None
        );
    }

    #[test]
    fn fluid_dispatch_keeps_exact_spellings() {
        // Regression guard for the fluid matching in
        // `bedrock_max_level`: sharing the initial or the
        // length of a valid fluid must not be enough --
        // prefixes, extensions, and same-length
        // near-misses reject, while the three exact
        // spellings still resolve.
        let values = ["0", "1", "2", "3", "4", "5", "6"];
        for fluid in ["water", "lava", "powder_snow"] {
            assert_eq!(
                bedrock_max_level(&values, fluid),
                Some(BEDROCK_MAX_LEVEL),
                "fluid {fluid:?} must resolve"
            );
        }
        for fluid in [
            "w", "wate", "watex", "waterx", "water ", "Water",
            "l", "lav", "lavx", "lava2", "Lava",
            "p", "powder", "powder_sno", "powder_snox",
            "powder_snowx", "powder snow", "Powder_snow",
            "", " milk",
        ] {
            assert_eq!(
                bedrock_max_level(&values, fluid),
                None,
                "fluid {fluid:?} must be rejected"
            );
        }
    }

    #[test]
    fn fluid_length_dispatch_rejects_every_mutation() {
        // Regression guard for matching the fluid
        // spellings directly: length must only select
        // the candidate, never accept it. Every
        // single-byte mutation of
        // each registered spelling (same length, so it
        // reaches the full comparison), every truncation
        // and extension (wrong length, so it must reject
        // without the comparison), and spellings whose
        // length collides with a different fluid's must
        // all reject, while the exact spellings resolve.
        let values = ["0", "1", "2", "3", "4", "5", "6"];
        for fluid in ["lava", "water", "powder_snow"] {
            assert_eq!(
                bedrock_max_level(&values, fluid),
                Some(BEDROCK_MAX_LEVEL),
                "fluid {fluid:?} must resolve"
            );
            for pos in 0..fluid.len() {
                let mut mutated = fluid.as_bytes().to_vec();
                mutated[pos] = if mutated[pos] == b'x' {
                    b'y'
                } else {
                    b'x'
                };
                let mutated = String::from_utf8(mutated).unwrap();
                assert_eq!(
                    bedrock_max_level(&values, &mutated),
                    None,
                    "mutated fluid {mutated:?} must be rejected"
                );
            }
            for cut in 0..fluid.len() {
                assert_eq!(
                    bedrock_max_level(&values, &fluid[..cut]),
                    None,
                    "truncated fluid {:?} must be rejected",
                    &fluid[..cut]
                );
            }
            for extended in [
                format!("{fluid}x"),
                format!("x{fluid}"),
                format!("{fluid} "),
            ] {
                assert_eq!(
                    bedrock_max_level(&values, &extended),
                    None,
                    "extended fluid {extended:?} must be rejected"
                );
            }
        }
        // Length collisions across fluids: a 4-byte
        // prefix of `water`, a 5-byte extension of
        // `lava`, and an 11-byte namespaced-looking
        // spelling dispatch to the wrong candidate and
        // must still reject on the full comparison.
        for fluid in ["wate", "lavax", "minecraft:w", "powder_snow "] {
            assert_eq!(
                bedrock_max_level(&values, fluid),
                None,
                "fluid {fluid:?} must be rejected"
            );
        }
    }

    #[test]
    fn java_layered_and_other_scales_do_not_resolve() {
        // Horizon's Java 1..=3 layered scale, a lone level, and
        // the full 0..=600 range are not Bedrock's 0..=6 scale:
        // no empty state or the wrong maximum for the bucket=6,
        // bottle=2 levels the caller writes.
        assert!(!is_bedrock_fill_scale(&["1", "2", "3"]));
        assert_eq!(bedrock_max_level(&["1", "2", "3"], "water"), None);
        assert!(!is_bedrock_fill_scale(&["1", "1"]));
        assert!(!is_bedrock_fill_scale(&["0", "1", "601"]));
        assert!(!is_bedrock_fill_scale(&["601"]));
        let owned: Vec<String> =
            (0..=600).map(|level| level.to_string()).collect();
        let refs: Vec<&str> =
            owned.iter().map(String::as_str).collect();
        assert!(!is_bedrock_fill_scale(&refs));
        assert_eq!(bedrock_max_level(&refs, "water"), None);
    }

    #[test]
    fn bedrock_fill_levels_zero_to_six_unsorted_with_duplicates() {
        // Registry order is not guaranteed and a per-state source may
        // repeat values; both must still resolve.
        assert!(is_bedrock_fill_scale(
            &["6", "0", "3", "3", "1", "5", "2", "4", "6"]
        ));
    }

    #[test]
    fn rejects_missing_and_non_integer_values() {
        assert!(!is_bedrock_fill_scale(&[]));
        for values in [
            &["true"][..],
            &["01", "2"][..],
            &["-1", "0"][..],
            &["+1"][..],
            &["+0"][..],
            &["00"][..],
            &[" 1"][..],
            &["1 "][..],
            &["4294967296"][..],
            &[""][..],
            &["6\n"][..],
            // Non-ASCII digits are not canonical spellings,
            // however digit-like they render.
            &["\u{661}"][..],
            &["\u{ff11}"][..],
            // One bad spelling rejects even an otherwise exact
            // scale.
            &["0", "1", "2", "3", "4", "5", "6", "06"][..],
            &["0", "1", "2", "3", "4", "5", "6", ""][..],
        ] {
            assert!(
                !is_bedrock_fill_scale(values),
                "values {values:?} must be rejected"
            );
        }
    }

    #[test]
    fn overlong_digit_string_rejects_without_full_scan_semantics() {
        // Regression guard for the single-digit match: a
        // corrupt over-long digit string (far past u32)
        // must reject -- alone and appended to an otherwise
        // exact scale -- exactly as the old scan-then-parse
        // path rejected it, and a long run of the maximum
        // digit is a level above the maximum, not a repeat
        // of the maximum level.
        let huge = "9".repeat(10_000);
        assert!(!is_bedrock_fill_scale(&[huge.as_str()]));
        assert_eq!(
            bedrock_max_level(
                &["0", "1", "2", "3", "4", "5", "6", huge.as_str()],
                "water"
            ),
            None
        );
        assert!(!is_bedrock_fill_scale(&["666666"]));
        // In-range spellings are unchanged by the match.
        assert!(is_bedrock_fill_scale(
            &["0", "1", "2", "3", "4", "5", "6"]
        ));
    }

    #[test]
    fn rejects_gapped_late_start_and_zero_only_ranges() {
        for values in [
            &["0", "2"][..],
            &["1", "3"][..],
            &["2", "3"][..],
            &["0"][..],
            // Missing one interior level of the exact scale.
            &["0", "1", "2", "4", "5", "6"][..],
            // Exact scale plus one level above the maximum.
            &["0", "1", "2", "3", "4", "5", "6", "7"][..],
        ] {
            assert!(
                !is_bedrock_fill_scale(values),
                "values {values:?} must be rejected"
            );
        }
    }

    #[test]
    fn single_digit_match_keeps_exact_scale_semantics() {
        // The caller's real shape: one entry per registered
        // block state, so each level repeats once per
        // `cauldron_liquid` value (21 entries) -- still the
        // exact scale. A canonical two-digit level appended
        // after the mask has filled must still reject (the
        // scan may not stop early), as must a digit above
        // the maximum in that position, and fewer entries
        // than levels reject however distinct they are.
        let per_state: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
            .iter()
            .copied()
            .cycle()
            .take(21)
            .collect();
        assert!(is_bedrock_fill_scale(&per_state));
        assert_eq!(bedrock_max_level(&per_state, "water"), Some(6));
        for extra in ["10", "7", "06", ""] {
            let mut with_extra = per_state.clone();
            with_extra.push(extra);
            assert!(
                !is_bedrock_fill_scale(&with_extra),
                "extra {extra:?} after a full scale must reject"
            );
        }
        assert!(!is_bedrock_fill_scale(&["0", "1", "2", "3", "4", "5"]));
        assert!(BEDROCK_MAX_LEVEL <= 6);
    }

    #[test]
    fn level_mask_has_a_distinct_bit_per_level() {
        // Regression guard for the mask width: the full mask
        // is derived from BEDROCK_MAX_LEVEL, so the constant
        // must leave room for the sentinel inside the u8
        // mask (and stay inside the i32 cast in
        // block_tick), and every level must own a distinct
        // bit -- omitting any single level, including the
        // maximum, rejects the scale, while the complete
        // scale resolves.
        assert!(BEDROCK_MAX_LEVEL < 31);
        assert!(i32::try_from(BEDROCK_MAX_LEVEL).is_ok());
        let full: Vec<String> = (0..=BEDROCK_MAX_LEVEL)
            .map(|level| level.to_string())
            .collect();
        let full_refs: Vec<&str> =
            full.iter().map(String::as_str).collect();
        assert!(is_bedrock_fill_scale(&full_refs));
        for omit in 0..=BEDROCK_MAX_LEVEL {
            let partial: Vec<&str> = full_refs
                .iter()
                .copied()
                .filter(|value| {
                    value.parse::<u32>().ok() != Some(omit)
                })
                .collect();
            assert!(
                !is_bedrock_fill_scale(&partial),
                "scale missing level {omit} must be rejected"
            );
        }
    }

    #[test]
    fn level_bit_table_accepts_exactly_the_level_digits() {
        // Regression guard for the table lookup in
        // `level_bit`: every lone ASCII byte (the only
        // single-byte `&str` values) must map to its
        // level bit iff it is a level digit
        // `0`..=maximum, and to the invalid sentinel
        // otherwise -- a table entry leaking a level
        // bit (or the sentinel colliding with one)
        // would silently widen or narrow the registered
        // scale. Bytes just below `b'0'`, at/above the
        // digit past the maximum, and NUL must all be
        // the sentinel, never a level bit. Then every
        // ASCII byte appended to the exact scale must
        // accept iff it is a level digit.
        for byte in 0u8..=0x7f {
            let value = [byte as char].iter().collect::<String>();
            let expected =
                if (b'0'..=b'0' + BEDROCK_MAX_LEVEL as u8)
                    .contains(&byte)
                {
                    1u8 << (byte - b'0')
                } else {
                    INVALID_LEVEL_BIT
                };
            assert_eq!(
                level_bit(&value), expected,
                "byte {byte:#04x} level_bit mismatch"
            );
        }
        // Non-single-byte values substitute byte 0, so
        // a leading level digit must not leak its bit:
        // multi-digit, signed, spaced, and empty
        // spellings, and multi-byte characters however
        // digit-like, are all the sentinel.
        for value in ["", "00", "06", "6\n", "6 ", " 6", "+6", "-0"] {
            assert_eq!(
                level_bit(value), INVALID_LEVEL_BIT,
                "value {value:?} must be the sentinel"
            );
        }
        for codepoint in 0x80u32..=0x7ff {
            let value = char::from_u32(codepoint).unwrap().to_string();
            assert_eq!(
                level_bit(&value), INVALID_LEVEL_BIT,
                "codepoint {codepoint:#x} must be the sentinel"
            );
        }
        assert_eq!(INVALID_LEVEL_BIT & FULL_LEVEL_MASK, 0);
        for byte in 0u8..=0x7f {
            let extra = [byte as char].iter().collect::<String>();
            let values = ["0", "1", "2", "3", "4", "5", "6", &extra];
            let expected =
                (b'0'..=b'0' + BEDROCK_MAX_LEVEL as u8).contains(&byte);
            assert_eq!(
                is_bedrock_fill_scale(&values),
                expected,
                "byte {byte:#04x} ({extra:?}) acceptance mismatch"
            );
        }
    }

    #[test]
    fn chunk_sentinel_scan_keeps_exact_scale_semantics() {
        // Regression guard for the mask scan with its
        // sentinel tested once per chunk: the registered
        // order repeats 0..=6 once per liquid (21
        // entries), so the mask fills on the seventh
        // entry. An invalid or above-maximum entry at
        // any position after that must still reject --
        // stopping the scan at a full mask, or testing
        // the sentinel only on some chunks, would plan
        // on a scale the block cannot represent.
        let per_state: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
            .iter()
            .copied()
            .cycle()
            .take(21)
            .collect();
        assert!(is_bedrock_fill_scale(&per_state));
        for pos in 7..per_state.len() {
            for bad in ["7", "06", ""] {
                let mut values = per_state.clone();
                values[pos] = bad;
                assert!(
                    !is_bedrock_fill_scale(&values),
                    "bad {bad:?} at tail position {pos} must reject"
                );
                assert_eq!(
                    bedrock_max_level(&values, "water"),
                    None,
                    "bad {bad:?} at tail position {pos} must not plan"
                );
            }
        }
        // The mask filling on the very last entry still
        // accepts, and an invalid entry before it fills
        // rejects even though the rest completes the scale.
        assert!(is_bedrock_fill_scale(
            &["0", "0", "1", "1", "2", "3", "4", "5", "6"]
        ));
        assert!(!is_bedrock_fill_scale(
            &["7", "0", "1", "2", "3", "4", "5", "6"]
        ));
        // A missing level padded with duplicates past the
        // length guard: every entry is a valid digit and
        // there are more entries than levels, so only the
        // mask check can reject it. (The shorter
        // missing-level cases above reject on length
        // alone and never reach the mask.)
        for omit in ["0", "3", "6"] {
            let padded: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
                .iter()
                .copied()
                .filter(|value| *value != omit)
                .cycle()
                .take(21)
                .collect();
            assert!(
                !is_bedrock_fill_scale(&padded),
                "duplicate-padded scale missing {omit} must reject"
            );
        }
    }

    #[test]
    fn canonical_chunks_keep_exact_scale_semantics() {
        // Regression guard for the single-pass scan over
        // canonical chunks: whole repeats of the 0..=6
        // chunk (one per liquid in the registered shape)
        // accept, a deviation that still forms the exact
        // scale accepts too, and a deviation that breaks
        // it rejects wherever it sits, including in a
        // later chunk.
        for chunks in 1..=3usize {
            let per_state: Vec<&str> =
                ["0", "1", "2", "3", "4", "5", "6"]
                    .iter()
                    .copied()
                    .cycle()
                    .take(7 * chunks)
                    .collect();
            assert!(
                is_bedrock_fill_scale(&per_state),
                "{chunks} canonical chunk(s) must accept"
            );
            assert_eq!(
                bedrock_max_level(&per_state, "water"),
                Some(6)
            );
        }
        let per_state: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
            .iter()
            .copied()
            .cycle()
            .take(21)
            .collect();
        // Swapped inside a chunk: not canonical order, but
        // still the exact scale.
        let mut swapped = per_state.clone();
        swapped.swap(0, 1);
        assert!(is_bedrock_fill_scale(&swapped));
        // A chunk missing the maximum (duplicated empty
        // level instead) still forms the exact scale via
        // the other chunks.
        let mut duplicated = per_state.clone();
        duplicated[6] = "0";
        assert!(is_bedrock_fill_scale(&duplicated));
        // A length that is not a whole number of chunks
        // keeps the general semantics both ways.
        let mut extended = per_state.clone();
        extended.push("3");
        assert!(is_bedrock_fill_scale(&extended));
        extended.push("7");
        assert!(!is_bedrock_fill_scale(&extended));
        // An invalid entry in any chunk position rejects,
        // even though the remaining chunks are canonical.
        for pos in [0, 6, 7, 13, 14, 20] {
            for bad in ["7", "06", ""] {
                let mut values = per_state.clone();
                values[pos] = bad;
                assert!(
                    !is_bedrock_fill_scale(&values),
                    "bad {bad:?} at chunk position {pos} must reject"
                );
                assert_eq!(
                    bedrock_max_level(&values, "water"),
                    None,
                    "bad {bad:?} at chunk position {pos} must not plan"
                );
            }
        }
        // Zero chunks must not accept vacuously.
        assert!(!is_bedrock_fill_scale(&[]));
        assert_eq!(bedrock_max_level(&[], "water"), None);
    }

    #[test]
    fn general_scan_rejects_invalid_at_chunk_boundaries() {
        // Regression guard for the mask scan on a
        // non-canonical ordering: start from a swapped
        // exact scale, then place an invalid entry
        // on each side of every chunk boundary. The
        // per-chunk sentinel test must reject wherever
        // the bad entry sits -- including the last entry
        // of a chunk and the first of the next -- while
        // the unmodified swapped scale and a valid
        // duplicate appended past the last full chunk
        // (a partial final chunk) still accept.
        let mut swapped: Vec<&str> =
            ["0", "1", "2", "3", "4", "5", "6"]
                .iter()
                .copied()
                .cycle()
                .take(21)
                .collect();
        swapped.swap(0, 1);
        assert!(is_bedrock_fill_scale(&swapped));
        let mut extended = swapped.clone();
        extended.push("6");
        assert!(is_bedrock_fill_scale(&extended));
        for pos in [0, 6, 7, 13, 14, 20] {
            for bad in ["7", "9", "06", "", " 6"] {
                let mut values = swapped.clone();
                values[pos] = bad;
                assert!(
                    !is_bedrock_fill_scale(&values),
                    "bad {bad:?} at boundary position {pos} \
                     must reject in the scan"
                );
                assert_eq!(
                    bedrock_max_level(&values, "lava"),
                    None,
                    "bad {bad:?} at boundary position {pos} \
                     must not plan"
                );
            }
        }
        // An invalid entry in the partial final chunk
        // rejects too: the sentinel test runs for the
        // remainder chunk, not only full chunks.
        let mut bad_tail = swapped.clone();
        bad_tail.push("7");
        assert!(!is_bedrock_fill_scale(&bad_tail));
    }

    #[test]
    fn single_pass_scan_decides_late_deviation_after_canonical_prefix() {
        // Regression guard for removing the canonical
        // pre-scan: a long canonical prefix must neither
        // accept on its own nor hide a late deviation.
        // Ten canonical chunks accept; replacing only
        // the very last entry with an invalid or
        // above-maximum spelling rejects and must not
        // plan, and appending one after the prefix (a
        // length that is not a whole number of chunks)
        // rejects the same way. A valid duplicate in
        // that last position still accepts, so the
        // verdict comes from the entry itself, not from
        // its position.
        let canonical: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
            .iter()
            .copied()
            .cycle()
            .take(70)
            .collect();
        assert!(is_bedrock_fill_scale(&canonical));
        assert_eq!(bedrock_max_level(&canonical, "water"), Some(6));
        for bad in ["7", "9", "06", "", " 6"] {
            let mut replaced = canonical.clone();
            *replaced.last_mut().unwrap() = bad;
            assert!(
                !is_bedrock_fill_scale(&replaced),
                "bad {bad:?} as the last of 70 entries must reject"
            );
            assert_eq!(
                bedrock_max_level(&replaced, "powder_snow"),
                None,
                "bad {bad:?} as the last of 70 entries must not plan"
            );
            let mut appended = canonical.clone();
            appended.push(bad);
            assert!(
                !is_bedrock_fill_scale(&appended),
                "bad {bad:?} appended after 70 canonical entries \
                 must reject"
            );
        }
        let mut duplicated = canonical.clone();
        *duplicated.last_mut().unwrap() = "0";
        assert!(is_bedrock_fill_scale(&duplicated));
    }

    #[test]
    fn exact_registered_count_unroll_keeps_general_semantics() {
        // Regression guard for the unrolled 21-entry
        // path: it must decide exactly as the general
        // scan does, with no order or content assumed.
        // A shuffled 21-entry exact scale accepts and
        // plans; an invalid or above-maximum entry at
        // ANY of the 21 positions rejects (the grouped
        // sentinel tests must neither skip a position
        // before its group's test nor let a later group
        // mask an earlier invalid entry); a level
        // missing from all 21 entries rejects however
        // the duplicates are padded. The neighbouring
        // lengths fall
        // through to the general scan and keep its
        // verdicts both ways.
        let shuffled: Vec<&str> = [
            "6", "0", "3", "3", "1", "5", "2", "4", "6", "0", "1",
            "2", "3", "4", "5", "6", "5", "4", "3", "2", "1",
        ]
        .to_vec();
        assert_eq!(shuffled.len(), 21);
        assert!(is_bedrock_fill_scale(&shuffled));
        assert_eq!(bedrock_max_level(&shuffled, "water"), Some(6));
        for pos in 0..shuffled.len() {
            for bad in ["7", "06", ""] {
                let mut values = shuffled.clone();
                values[pos] = bad;
                assert!(
                    !is_bedrock_fill_scale(&values),
                    "bad {bad:?} at unrolled position {pos} \
                     must reject"
                );
                assert_eq!(
                    bedrock_max_level(&values, "lava"),
                    None,
                    "bad {bad:?} at unrolled position {pos} \
                     must not plan"
                );
            }
        }
        for omit in ["0", "3", "6"] {
            let padded: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
                .iter()
                .copied()
                .filter(|value| *value != omit)
                .cycle()
                .take(21)
                .collect();
            assert!(
                !is_bedrock_fill_scale(&padded),
                "21 entries missing level {omit} must reject"
            );
        }
        // 20 and 22 entries: general-scan fallback,
        // same verdicts.
        assert!(is_bedrock_fill_scale(&shuffled[..20]));
        let mut extended = shuffled.clone();
        extended.push("3");
        assert!(is_bedrock_fill_scale(&extended));
        let mut bad_extended = shuffled.clone();
        bad_extended.push("7");
        assert!(!is_bedrock_fill_scale(&bad_extended));
    }

    #[test]
    fn full_chunk_scan_keeps_general_semantics_across_remainder() {
        // Regression guard for scanning full chunks
        // through `as_chunks` + `level_mask_chunk`
        // with only the tail scanned entry by entry:
        // every length from one chunk through four
        // chunks of the exact scale accepts (21 goes
        // through the unroll, its neighbours through
        // the general scan), and on a 25-entry scale
        // (three full chunks plus a 4-entry remainder)
        // an invalid or above-maximum entry at ANY
        // position -- inside a full chunk, on a chunk
        // boundary, or in the remainder tail -- rejects
        // and must not plan, exactly as the plain
        // `chunks` scan decided. A level missing from
        // all 25 entries rejects however the duplicates
        // are padded, so the remainder scan cannot
        // invent the missing bit either.
        for len in LEVEL_COUNT..=4 * LEVEL_COUNT {
            let values: Vec<&str> =
                ["0", "1", "2", "3", "4", "5", "6"]
                    .iter()
                    .copied()
                    .cycle()
                    .take(len)
                    .collect();
            assert!(
                is_bedrock_fill_scale(&values),
                "{len}-entry exact scale must accept"
            );
            assert_eq!(
                bedrock_max_level(&values, "water"),
                Some(6),
                "{len}-entry exact scale must plan"
            );
        }
        let base: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
            .iter()
            .copied()
            .cycle()
            .take(25)
            .collect();
        assert_eq!(base.len() % LEVEL_COUNT, 4);
        for pos in 0..base.len() {
            for bad in ["7", "06", ""] {
                let mut values = base.clone();
                values[pos] = bad;
                assert!(
                    !is_bedrock_fill_scale(&values),
                    "bad {bad:?} at position {pos} of 25 \
                     must reject"
                );
                assert_eq!(
                    bedrock_max_level(&values, "lava"),
                    None,
                    "bad {bad:?} at position {pos} of 25 \
                     must not plan"
                );
            }
        }
        for omit in ["0", "3", "6"] {
            let padded: Vec<&str> = ["0", "1", "2", "3", "4", "5", "6"]
                .iter()
                .copied()
                .filter(|value| *value != omit)
                .cycle()
                .take(25)
                .collect();
            assert!(
                !is_bedrock_fill_scale(&padded),
                "25 entries missing level {omit} must reject"
            );
        }
    }

    #[test]
    fn registered_chunks_union_across_groups() {
        // Regression guard for the zero-copy chunk views
        // on the 21-entry path: no single group needs to
        // hold the whole scale -- the mask is the union
        // across all three groups -- and an invalid
        // entry in the last group still rejects even
        // when the first two groups already filled the
        // mask (the per-group sentinel test must not
        // stop at a full mask).
        let groups: [&str; 21] = [
            // Missing 6.
            "0", "1", "2", "3", "4", "5", "0",
            // Missing 0.
            "1", "2", "3", "4", "5", "6", "1",
            // Missing 3.
            "0", "1", "2", "4", "5", "6", "0",
        ];
        assert!(is_bedrock_fill_scale(&groups));
        assert_eq!(bedrock_max_level(&groups, "water"), Some(6));
        let mut full_then_bad = groups;
        full_then_bad[..14].copy_from_slice(&[
            "0", "1", "2", "3", "4", "5", "6", "0", "1", "2",
            "3", "4", "5", "6",
        ]);
        full_then_bad[20] = "7";
        assert!(!is_bedrock_fill_scale(&full_then_bad));
        assert_eq!(
            bedrock_max_level(&full_then_bad, "water"),
            None
        );
    }

    #[test]
    fn as_chunks_tail_decides_every_remainder_length() {
        // Regression guard for the `as_chunks` general
        // scan and for dropping the separate
        // post-tail sentinel test: for every remainder
        // length, on both one- and two-chunk scales
        // (never the 21-entry unroll), the exact scale
        // accepts and plans, while an invalid or
        // above-maximum entry at ANY tail position
        // rejects and must not plan -- the final mask
        // equality alone has to catch a sentinel set
        // only in the tail. The tail must also be able
        // to supply a level the full chunks lack, and
        // losing that tail entry rejects again.
        for full_chunks in [1usize, 2] {
            for remainder in 1..LEVEL_COUNT {
                let len = full_chunks * LEVEL_COUNT + remainder;
                let base: Vec<&str> =
                    ["0", "1", "2", "3", "4", "5", "6"]
                        .iter()
                        .copied()
                        .cycle()
                        .take(len)
                        .collect();
                assert_eq!(base.len() % LEVEL_COUNT, remainder);
                assert!(
                    is_bedrock_fill_scale(&base),
                    "{len}-entry exact scale must accept"
                );
                assert_eq!(
                    bedrock_max_level(&base, "water"),
                    Some(BEDROCK_MAX_LEVEL),
                    "{len}-entry exact scale must plan"
                );
                for pos in full_chunks * LEVEL_COUNT..len {
                    for bad in ["7", "06", ""] {
                        let mut values = base.clone();
                        values[pos] = bad;
                        assert!(
                            !is_bedrock_fill_scale(&values),
                            "bad {bad:?} at tail position {pos} \
                             of {len} must reject"
                        );
                        assert_eq!(
                            bedrock_max_level(&values, "lava"),
                            None,
                            "bad {bad:?} at tail position {pos} \
                             of {len} must not plan"
                        );
                    }
                }
            }
        }
        // The maximum level supplied only by the tail.
        assert!(is_bedrock_fill_scale(
            &["0", "1", "2", "3", "4", "5", "0", "6"]
        ));
        assert!(!is_bedrock_fill_scale(
            &["0", "1", "2", "3", "4", "5", "0", "0"]
        ));
        assert_eq!(
            bedrock_max_level(
                &["0", "1", "2", "3", "4", "5", "0", "7"],
                "powder_snow"
            ),
            None
        );
    }

    #[test]
    fn fluid_gate_and_scale_gate_both_must_pass() {
        // Regression guard for the early return on a
        // fluid miss in `bedrock_max_level`: neither
        // gate alone may plan. A registered fluid on a
        // broken or empty scale returns `None` (the
        // early return must not skip the scale scan
        // for a hit), an unregistered fluid -- including
        // a same-length near-miss of each registered
        // spelling -- on the exact scale returns `None`
        // (the scale scan must not rescue a fluid
        // miss), and only the registered-fluid /
        // exact-scale combination resolves.
        let exact = ["0", "1", "2", "3", "4", "5", "6"];
        let broken = ["0", "1", "2", "3", "4", "5", "7"];
        for fluid in ["lava", "water", "powder_snow"] {
            assert_eq!(
                bedrock_max_level(&exact, fluid),
                Some(BEDROCK_MAX_LEVEL),
                "fluid {fluid:?} on the exact scale must plan"
            );
            assert_eq!(
                bedrock_max_level(&broken, fluid),
                None,
                "fluid {fluid:?} on a broken scale must not plan"
            );
            assert_eq!(
                bedrock_max_level(&[], fluid),
                None,
                "fluid {fluid:?} on an empty scale must not plan"
            );
        }
        for fluid in ["lavx", "watex", "powder_snox", "milk", ""] {
            assert_eq!(
                bedrock_max_level(&exact, fluid),
                None,
                "fluid {fluid:?} on the exact scale must not plan"
            );
            assert_eq!(
                bedrock_max_level(&broken, fluid),
                None,
                "fluid {fluid:?} on a broken scale must not plan"
            );
        }
    }

    #[test]
    fn scale_verdict_matches_naive_reference_on_randomized_scales() {
        // Regression guard for destructuring the
        // 21-entry unroll's groups with `as_chunks` +
        // pattern instead of `split_at` + per-group
        // array conversions: over deterministic
        // pseudo-random scales of every length
        // 0..=28 (below one chunk, whole chunks
        // including the 21-entry unroll, and every
        // remainder), the verdict must equal a naive
        // reference -- every entry a canonical level
        // spelling and every level present at least
        // once -- with no length or position deciding
        // differently from the reference.
        let pool = [
            "0", "1", "2", "3", "4", "5", "6", "7", "", "06", "x",
            "10",
        ];
        let mut state = 0x1234_5678u32;
        let mut next = move || {
            state = state
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            pool[(state >> 24) as usize % pool.len()]
        };
        for len in 0..=28usize {
            for _ in 0..400 {
                let values: Vec<&str> =
                    (0..len).map(|_| next()).collect();
                let expected = values.iter().all(|value| {
                    matches!(
                        *value,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6"
                    )
                }) && ["0", "1", "2", "3", "4", "5", "6"]
                    .iter()
                    .all(|level| values.contains(level));
                assert_eq!(
                    is_bedrock_fill_scale(&values),
                    expected,
                    "values {values:?} verdict mismatch"
                );
                assert_eq!(
                    bedrock_max_level(&values, "water"),
                    expected.then_some(BEDROCK_MAX_LEVEL),
                    "values {values:?} must plan iff exact"
                );
            }
        }
    }
}

//! Bedrock status: live in `src/server.rs`
//! `broadcast_container_lid` (open + close paths) — it takes the
//! chest/trapped/ender/shulker lid sound from [`edge_sound`] and
//! every storage lid sound position from [`chest_center`], so a
//! double chest sounds at the midpoint of both halves instead of
//! the clicked half. The barrel sound itself stays a
//! LevelSoundEvent cue in `src/animations.rs` (that wire id is
//! owned there, not a PlaySound name); only its position comes
//! from here, so [`edge_sound`] deliberately has no barrel arm:
//! a second, unreachable PlaySound selection for the barrel
//! would be a duplicate owner of the same output.
//! Sound selection and position for opening and closing storage.
//! Refusing a locked chest has no selection here: the live Bedrock
//! sound table carries no locked-chest id, so none is invented.
//!
//! Harmonized Horizon -> Bedrock: upstream returns Java sound ids
//! (`minecraft:block.chest.open`, `...shulker_box.open`,
//! `...ender_chest.open`, `...barrel.open`, plus copper-chest hinge
//! variants via `chest_hinge_sound`), which a Bedrock client cannot
//! play. The Bedrock ids below are the PlaySound names the live
//! container path broadcasts: chest `random.chestopen/closed`,
//! ender chest `random.enderchestopen/closed`, shulker box
//! `random.shulkerboxopen/closed`. The upstream barrel arm
//! (`minecraft:block.barrel.open/close`) is not copied as a
//! PlaySound name: production barrel sound is the
//! LevelSoundEvent cue owned by `src/animations.rs`, so
//! `edge_sound("barrel", ..)` is `None` here and the caller
//! routes barrels to that cue instead of consulting
//! [`edge_sound`] (it still takes the position from
//! [`chest_center`] first).
//! Copper chests do not exist in Bedrock 1.21.50, so a copper-chest
//! name falls back to the plain chest hinge sound instead of an
//! unplayable Java copper variant.
use horizon_core::position::BlockPos;

/// Bedrock PlaySound names for storage lids — this module is
/// the single production owner (the caller plays only what
/// [`edge_sound`] returns). The two `pub` open names exist
/// solely so the `src/animations.rs` catalog references them
/// instead of keeping its own copies; the close names and the
/// shulker pair have no external caller, so they stay private.
/// Known remaining duplicates (integrator-owned, outside this
/// file; neither selects production lid output, so this module
/// stays the single production owner, but both are owed
/// deletion by their owners): the animations catalog still
/// defines its own catalog-only `sound::SHULKER_BOX_OPEN/CLOSE`
/// copies of the shulker names below (it should reference this
/// module instead, as it does for chest/ender), and
/// `horizon_client_lib::mobs::transport_items::chest_hinge_sound`
/// is a dead Java-id hinge selection with no caller in
/// `src/`/`crates/`/`tests/`/`examples/`. The
/// `random.chestopen/closed` literals in `src/commands.rs`
/// `COMMON_SOUNDS` are the `Sound` soft-enum completion list,
/// not a lid selection, so they are not a duplicate owner.
pub const CHEST_OPEN: &str = "random.chestopen";
const CHEST_CLOSE: &str = "random.chestclosed";
pub const ENDER_CHEST_OPEN: &str = "random.enderchestopen";
const ENDER_CHEST_CLOSE: &str = "random.enderchestclosed";
const SHULKER_BOX_OPEN: &str = "random.shulkerboxopen";
const SHULKER_BOX_CLOSE: &str = "random.shulkerboxclosed";

/// Both opener edges use the same midpoint for a paired (double) chest.
///
/// Only a horizontally adjacent partner is a pair: vanilla double
/// chests never form diagonally, vertically, or across a gap, so a
/// non-adjacent `other` (stale partner, diagonal neighbour, the same
/// cell) is ignored and the sound stays on `first` instead of
/// drifting to a midpoint between two unrelated blocks.
#[must_use]
pub fn chest_center(first: BlockPos, other: Option<BlockPos>) -> [f64; 3] {
    // A paired partner is exactly one cell away on one
    // horizontal axis and level on y, so the shared midpoint
    // is `first`'s own centre moved half a block toward the
    // partner on that one axis alone. That skips widening
    // and averaging all three axes (six `i32 -> f64`
    // conversions and three divisions for a pair) and never
    // adds two coordinates, so nothing overflows near the
    // coordinate limit: every `i32` centre (`coord + 0.5`)
    // and the half-block step are exact in `f64`, so the
    // result is bit-identical to averaging the two centres,
    // extremes included.
    let mut center = [
        f64::from(first.x) + 0.5,
        f64::from(first.y) + 0.5,
        f64::from(first.z) + 0.5,
    ];
    if let Some(partner) = other {
        if partner.y == first.y {
            // `checked_sub`, not a wrapping/plain i32
            // difference: cells near opposite coordinate
            // limits differ by far more than one, and a
            // wrapping difference would alias that gap to
            // `-1` and fake a pair across the world. A
            // `None` (difference outside `i32`) can never be
            // the `±1`/`0` a real pair needs, so it falls
            // through unpaired — the same verdict the old
            // widened i64 Manhattan distance gave, without
            // four i64 conversions, two `abs` calls, and a
            // second axis comparison to pick the step.
            // Decide on the x difference first: a pair needs
            // it in `-1..=1`, so any other value (including
            // the overflow `None`) is unpaired whatever z
            // holds and the z difference is never computed.
            // For `±1` the pair condition on z is exactly
            // `partner.z == first.z`, so a plain equality
            // replaces the second `checked_sub`; only the
            // `0` arm still needs the z difference. The four
            // accepted `(dx, dz)` pairs are unchanged.
            match partner.x.checked_sub(first.x) {
                Some(1) if partner.z == first.z => center[0] += 0.5,
                Some(-1) if partner.z == first.z => center[0] -= 0.5,
                Some(0) => match partner.z.checked_sub(first.z) {
                    Some(1) => center[2] += 0.5,
                    Some(-1) => center[2] -= 0.5,
                    _ => {}
                },
                _ => {}
            }
        }
    }
    center
}

/// The Bedrock sound when the first viewer opens or the last viewer
/// closes a menu, or `None` for a block with no storage lid sound.
///
/// `name` is the block id, bare (the spelling the live caller
/// passes, canonicalised from the container kind) or with the
/// `minecraft:` namespace, optionally carrying the tree's
/// block-state suffix (`minecraft:chest[facing_direction=2]`, the
/// snapshot-name form `registry.rs` parses and
/// `horizon-items`' `split_bedrock_state` strips): the suffix
/// never changes which lid a block has, so a state-carrying name
/// must not silently lose its sound. Only a well-formed suffix
/// (non-empty `key=value` pairs with no duplicated property,
/// a real state name — starting with a letter, optionally
/// carrying the `minecraft:` prefix the tree's state tables
/// also emit, e.g. `chest[minecraft:facing_direction=2]` —
/// and a value that is a number or a word, the shape
/// `block_entity_ticks` likewise strips) is stripped. The
/// embedded-state spelling the tree also carries puts one
/// space after each comma
/// (`chest[facing_direction=2, waterlogged=false]`, the form
/// `block_landing`/`living_fall` trim for and
/// `block_entity_ticks` accepts); that one space is part of
/// the spelling, any other whitespace is not. A
/// malformed one (`chest[]`, `chest[facing]`,
/// `chest[facing_direction=2,facing_direction=3]` — the same
/// property repeated in the prefixed spelling counts too —
/// a digit- or underscore-led state name, a foreign-prefixed
/// state name like `custom:facing_direction=2`, a mixed value
/// like `facing_direction=2a`, more states than any vanilla
/// block carries, trailing junk after `]`) is not
/// a name this server emits and gets no sound. Any other
/// namespace, a second `:`, or an
/// empty half is not a vanilla storage id — a foreign/modded
/// `custom:chest` is not the vanilla chest and gets no lid sound,
/// the same exact-id rule `block_entity_ticks` applies. Matching
/// on the bare name is exact per storage block, not a
/// substring/suffix test, so e.g. `chest_minecart` does not claim
/// a chest lid sound and a made-up
/// `plaid_shulker_box`/`fake_copper_chest` gets no sound.
/// The shulker set is the plain box, Bedrock's `undyed_shulker_box`,
/// the 16 dye colours, plus the Bedrock legacy name
/// `silver_shulker_box` (legacy light gray).
pub fn edge_sound(name: &str, open: bool) -> Option<&'static str> {
    // Fast path for the only spellings the live caller passes:
    // the four bare names canonicalised from the container kind
    // (see the group-order note below). An exact match here
    // skips both `split_once` scans (`[` and `:`) and the group
    // comparisons the general path below pays even for `chest`;
    // every other spelling — namespaced, state-suffixed,
    // coloured/copper, foreign, lookalike — falls through to
    // that path unchanged, so the result is identical for every
    // input. These four names deliberately also stay in the
    // general lists below (the namespaced/suffixed forms of the
    // same blocks classify there); the regression test pins the
    // two paths to the same sound on both edges so they cannot
    // drift apart.
    let fast = match name {
        "chest" | "trapped_chest" => Some((CHEST_OPEN, CHEST_CLOSE)),
        "ender_chest" => Some((ENDER_CHEST_OPEN, ENDER_CHEST_CLOSE)),
        "shulker_box" => Some((SHULKER_BOX_OPEN, SHULKER_BOX_CLOSE)),
        _ => None,
    };
    if let Some((open_sound, close_sound)) = fast {
        return Some(if open { open_sound } else { close_sound });
    }
    // Classify the bare id before touching any block-state
    // suffix (see the doc above): a foreign, lookalike, or
    // non-storage id gets no lid sound whatever suffix it
    // carries, so it must not pay for validating one — the
    // same early reject `block_entity_ticks` applies to a
    // non-block-id bare half. Only a name that already
    // classified as storage pays the suffix walk below, and
    // a malformed suffix still silences it, so the result is
    // unchanged for every input.
    // Bounded id scan: the longest id the classification
    // below can accept is `minecraft:` plus the longest
    // storage name (`waxed_weathered_copper_chest`), so a
    // longer name is storage only if its `[` starts the
    // suffix within that bound. Searching just those bytes
    // for `[` (and reusing the position as the split, so
    // the prefix is never scanned twice) rejects an
    // arbitrarily long corrupt id — no suffix, a suffix
    // starting past the bound, a huge foreign namespace —
    // after a bounded scan instead of `split_once` walking
    // the whole string to prove the same `None`. A name
    // within the bound pays one length compare and the same
    // `split_once` as before. `[` is ASCII, so its byte
    // position is always a char boundary even after
    // multibyte bytes. If a longer storage name is ever
    // added below, this bound must grow with it; the
    // regression test pins the longest namespaced,
    // suffixed name exactly at the bound.
    const MAX_ID_LEN: usize =
        "minecraft:waxed_weathered_copper_chest".len();
    let (id, suffix) = if name.len() > MAX_ID_LEN {
        match name.as_bytes()[..=MAX_ID_LEN]
            .iter()
            .position(|b| *b == b'[')
        {
            Some(pos) => (&name[..pos], Some(&name[pos + 1..])),
            None => return None,
        }
    } else {
        match name.split_once('[') {
            Some((id, rest)) => (id, Some(rest)),
            None => (name, None),
        }
    };
    // Strip the one vanilla namespace prefix instead of
    // scanning for the first `:`: no storage name below is
    // empty or contains `:`, so an id that keeps a colon —
    // a foreign namespace (`custom:chest`), a second colon
    // (`minecraft:minecraft:chest`, whose remainder after
    // the strip still carries one), an empty half
    // (`minecraft:`, `:chest`), or a near-miss prefix
    // (`minecraftx:chest`, which the strip does not touch)
    // — can never equal a storage name, and the exact
    // classification below rejects it before any suffix
    // walk, exactly as the previous `split_once(':')`
    // match did. That scan (a `memchr` over the whole id,
    // plus comparing the namespace half) ran on every
    // general-path name, bare ones included, just to
    // prove there was no colon to reject; the prefix strip
    // mismatches on the first byte or two of a bare or
    // foreign id (an `m`-led bare name like
    // `magenta_shulker_box` on the second) and compares
    // the ten prefix bytes once on a namespaced one.
    let bare = id.strip_prefix("minecraft:").unwrap_or(id);
    // Group order follows the live caller, which passes only
    // `chest`/`trapped_chest`/`ender_chest`/`shulker_box`
    // (canonicalised from the container kind): chest family
    // first, then ender, then the 19-name shulker list, so
    // `chest` matches on the first comparison instead of
    // failing all 19 shulker names plus ender first (21
    // comparisons), and the worst of the four live names
    // drops from 22 comparisons (`trapped_chest`) to 12
    // (`shulker_box`). The coloured shulker names, which no
    // live caller passes (the kind collapses them to
    // `shulker_box`), pay the extra chest/ender comparisons
    // instead. The groups are disjoint exact names, so the
    // result is unchanged for every input.
    let (open_sound, close_sound) = if matches!(
        bare,
        "chest"
            | "trapped_chest"
            | "copper_chest"
            | "exposed_copper_chest"
            | "weathered_copper_chest"
            | "oxidized_copper_chest"
            | "waxed_copper_chest"
            | "waxed_exposed_copper_chest"
            | "waxed_weathered_copper_chest"
            | "waxed_oxidized_copper_chest"
    ) {
        // Copper chest (the 8 Java names above: 4 oxidation
        // stages, waxed and unwaxed) has no
        // Bedrock 1.21.50 block or hinge sound; plain chest sound is
        // the playable fallback if such a name ever reaches here.
        (CHEST_OPEN, CHEST_CLOSE)
    } else if bare == "ender_chest" {
        (ENDER_CHEST_OPEN, ENDER_CHEST_CLOSE)
    } else if matches!(
        bare,
        "shulker_box"
            | "undyed_shulker_box"
            | "white_shulker_box"
            | "orange_shulker_box"
            | "magenta_shulker_box"
            | "light_blue_shulker_box"
            | "yellow_shulker_box"
            | "lime_shulker_box"
            | "pink_shulker_box"
            | "gray_shulker_box"
            | "light_gray_shulker_box"
            | "silver_shulker_box"
            | "cyan_shulker_box"
            | "purple_shulker_box"
            | "blue_shulker_box"
            | "brown_shulker_box"
            | "green_shulker_box"
            | "red_shulker_box"
            | "black_shulker_box"
    ) {
        (SHULKER_BOX_OPEN, SHULKER_BOX_CLOSE)
    } else {
        return None;
    };
    if let Some(rest) = suffix {
        let states = rest.strip_suffix(']')?;
        // Real state names start with a letter; values are a
        // number or a word (`facing_direction=2`,
        // `facing=north`). A digit/underscore-led name or a
        // mixed value (`2a`, `_north`) is no registry
        // spelling — the same rule `block_entity_ticks`
        // applies, so one malformed name cannot lose its
        // ticker yet keep its lid sound.
        // Single pass: the first byte is checked once, then
        // only the remaining bytes go through `all` — the
        // previous form rechecked that first byte as the
        // head of a second full `bytes()` scan. Identical
        // verdict: a lowercase first byte passes the
        // `all` predicate anyway.
        let word_ok = |s: &str| {
            let mut bytes = s.bytes();
            bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                && bytes.all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'_'
                })
        };
        // Single pass on the first byte: a value is a word
        // (lowercase-led, as `word_ok` rules keys) or a
        // number (digit-led, all digits) — the two classes
        // are disjoint on that byte, so dispatching on it
        // accepts exactly the union the previous
        // `word_ok(s) || all-digits` form did. A numeric
        // value (the common `facing_direction=2` shape) no
        // longer pays a doomed `word_ok` call plus a second
        // scan that rechecks its first byte as a digit, and
        // a word value pays the same one scan as before, so
        // no input does more work.
        let value_ok = |s: &str| {
            let mut bytes = s.bytes();
            match bytes.next() {
                Some(b) if b.is_ascii_lowercase() => bytes.all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'_'
                }),
                Some(b) if b.is_ascii_digit() => {
                    bytes.all(|b| b.is_ascii_digit())
                }
                _ => false,
            }
        };
        // A duplicated property is malformed, exactly as
        // the registry parser rules it: two values for one
        // state prove no single block state, so the name
        // must not claim a lid sound by dropping both.
        // The tree's state tables also emit keys with the
        // `minecraft:` prefix (`block_entity_ticks` accepts
        // that spelling): canonicalise before the word check
        // and the duplicate check, so `facing_direction=2`
        // beside `minecraft:facing_direction=3` is the same
        // duplicated property, never two states. A foreign
        // or doubled prefix keeps its colon and fails
        // `word_ok` below.
        // Seen keys in a fixed stack array: no allocation
        // just to spot a duplicate. No vanilla block carries
        // anywhere near 64 states (the same bound
        // `block_entity_ticks` applies), so a longer suffix
        // is no registry spelling and stays `None` instead
        // of being walked pair by pair — the previous
        // heap-spilling seen set accepted arbitrarily many
        // properties and rescanned every earlier key for
        // each new one, so a corrupt suffix with n distinct
        // keys cost O(n^2) comparisons plus heap growth
        // before it could claim a lid sound.
        let mut seen: [&str; 64] = [""; 64];
        let mut seen_len = 0usize;
        // Manual pair walk, not `states.split(',')`: the
        // split iterator must scan a pair to its terminating
        // comma before yielding it, so a corrupt suffix with
        // 64 valid states and an arbitrarily long tail after
        // the next comma paid a full scan of that tail
        // before the 64-state bound could reject the 65th
        // pair it starts. Here the bound is decided the
        // moment the comma after the 64th pair is seen —
        // a 65th pair exists whatever it holds, even an
        // empty one after a trailing comma — so the tail
        // is never scanned at all. Pairs within the bound
        // are split exactly as `split(',')` split them, so
        // the verdict is unchanged for every input.
        let mut rest = states;
        let mut first = true;
        loop {
            let (pair, tail) = match rest.find(',') {
                Some(pos) => (&rest[..pos], Some(&rest[pos + 1..])),
                None => (rest, None),
            };
            // The embedded-state spelling puts exactly one
            // space after each comma (see the doc above):
            // strip that one space from every pair after the
            // first before the key/duplicate checks, so
            // `facing_direction=2, facing_direction=3` is
            // still one duplicated property. A second space,
            // or one after `[`, stays in the key and fails
            // `word_ok` below — the same rule
            // `block_entity_ticks` applies, so one spelling
            // cannot keep its ticker yet lose its lid sound.
            let pair = if first {
                pair
            } else {
                pair.strip_prefix(' ').unwrap_or(pair)
            };
            first = false;
            let Some((k, v)) = pair.split_once('=') else {
                return None;
            };
            let k = k.strip_prefix("minecraft:").unwrap_or(k);
            // Duplicate check before key/value validation: a
            // repeated property is rejected whatever value it
            // carries, so that value must not be walked first
            // — with the value check ahead of the duplicate
            // scan, a corrupt suffix repeating an early key
            // with an arbitrarily long value paid a full
            // `value_ok` pass over it before the duplicate
            // could reject it. The key check is skipped for a
            // duplicate too: equality with an already-seen
            // key, which passed `word_ok` when it was stored,
            // proves this spelling of it is a valid word, so
            // walking an arbitrarily long repeated key byte
            // by byte before the duplicate scan could reject
            // it was pure waste (the scan's own length-first
            // comparisons already run either way). The only
            // case paying more is a non-duplicate invalid
            // key, which now pays that bounded scan (at most
            // 64 length-first comparisons) before `word_ok`
            // rejects it. All three conditions must hold and
            // none has side effects, so reordering them
            // changes no result; a well-formed suffix pays
            // the same three checks either way.
            if seen[..seen_len].contains(&k)
                || !word_ok(k)
                || !value_ok(v)
            {
                return None;
            }
            seen[seen_len] = k;
            seen_len += 1;
            match tail {
                None => break,
                // A comma after the 64th pair starts a 65th
                // pair: over the bound whatever it holds, so
                // reject here without scanning the tail (see
                // the walk note above). Below the bound the
                // tail is the next pair, empty included — a
                // trailing comma still yields its empty pair
                // and fails the `=` check above, exactly as
                // `split(',')` yielded it.
                Some(_) if seen_len == seen.len() => return None,
                Some(tail) => rest = tail,
            }
        }
    }
    Some(if open { open_sound } else { close_sound })
}

#[cfg(test)]
mod tests {
    use super::{chest_center, edge_sound};
    use horizon_core::position::BlockPos;

    #[test]
    fn center_single_paired_negative_and_extreme() {
        assert_eq!(
            chest_center(BlockPos::new(0, 64, -1), None),
            [0.5, 64.5, -0.5]
        );
        // Adjacent pair: midpoint on the shared face, other axes centred.
        assert_eq!(
            chest_center(BlockPos::new(0, 64, 0), Some(BlockPos::new(1, 64, 0))),
            [1.0, 64.5, 0.5]
        );
        assert_eq!(
            chest_center(BlockPos::new(-1, 64, 0), Some(BlockPos::new(0, 64, 0))),
            [0.0, 64.5, 0.5]
        );
        // Same midpoint rule on the z axis, not only x.
        assert_eq!(
            chest_center(BlockPos::new(0, 64, 0), Some(BlockPos::new(0, 64, -1))),
            [0.5, 64.5, 0.0]
        );
        // Not a vanilla pair (diagonal, vertical, gapped, same cell):
        // the partner is ignored, never a midpoint between blocks.
        for other in [
            BlockPos::new(1, 64, 1),
            BlockPos::new(0, 65, 0),
            BlockPos::new(2, 64, 0),
            BlockPos::new(0, 64, 0),
            BlockPos::new(i32::MIN, 64, 0),
        ] {
            assert_eq!(
                chest_center(BlockPos::new(0, 64, 0), Some(other)),
                [0.5, 64.5, 0.5],
                "other {other:?}"
            );
        }
        // Adjacent pair at the coordinate limit: widened before
        // adding/differencing, so no i32 overflow on either path.
        let c = chest_center(
            BlockPos::new(i32::MAX, 64, i32::MIN),
            Some(BlockPos::new(i32::MAX - 1, 64, i32::MIN)),
        );
        assert_eq!(c, [f64::from(i32::MAX), 64.5, f64::from(i32::MIN) + 0.5]);
    }

    #[test]
    fn paired_center_steps_half_block_toward_each_neighbour() {
        // Regression for computing the pair midpoint as
        // `first`'s centre stepped half a block toward the
        // partner instead of averaging both centres per
        // axis: all four horizontal directions land on the
        // shared face, the other axes stay centred, and the
        // step stays exact at both coordinate limits (where
        // the old per-axis average widened before adding).
        let first = BlockPos::new(10, 64, -10);
        for (other, expected) in [
            (BlockPos::new(11, 64, -10), [11.0, 64.5, -9.5]),
            (BlockPos::new(9, 64, -10), [10.0, 64.5, -9.5]),
            (BlockPos::new(10, 64, -9), [10.5, 64.5, -9.0]),
            (BlockPos::new(10, 64, -11), [10.5, 64.5, -10.0]),
        ] {
            assert_eq!(chest_center(first, Some(other)), expected, "{other:?}");
            // The midpoint is the same whichever half is clicked.
            assert_eq!(chest_center(other, Some(first)), expected, "{other:?}");
        }
        // Stepping outward to the limit and inward from it,
        // on both horizontal axes and both signs.
        for (a, b, expected) in [
            (
                BlockPos::new(i32::MAX - 1, 64, 0),
                BlockPos::new(i32::MAX, 64, 0),
                [f64::from(i32::MAX), 64.5, 0.5],
            ),
            (
                BlockPos::new(i32::MIN, 64, 0),
                BlockPos::new(i32::MIN + 1, 64, 0),
                [f64::from(i32::MIN) + 1.0, 64.5, 0.5],
            ),
            (
                BlockPos::new(0, 64, i32::MAX),
                BlockPos::new(0, 64, i32::MAX - 1),
                [0.5, 64.5, f64::from(i32::MAX)],
            ),
            (
                BlockPos::new(0, 64, i32::MIN + 1),
                BlockPos::new(0, 64, i32::MIN),
                [0.5, 64.5, f64::from(i32::MIN) + 1.0],
            ),
        ] {
            assert_eq!(chest_center(a, Some(b)), expected, "{a:?} {b:?}");
            assert_eq!(chest_center(b, Some(a)), expected, "{b:?} {a:?}");
        }
    }

    #[test]
    fn edge_sounds_per_storage_kind_both_edges() {
        for (name, open, close) in [
            ("chest", "random.chestopen", "random.chestclosed"),
            ("trapped_chest", "random.chestopen", "random.chestclosed"),
            // No Bedrock copper chest: playable plain-chest fallback.
            ("waxed_oxidized_copper_chest", "random.chestopen", "random.chestclosed"),
            ("ender_chest", "random.enderchestopen", "random.enderchestclosed"),
            ("shulker_box", "random.shulkerboxopen", "random.shulkerboxclosed"),
            ("undyed_shulker_box", "random.shulkerboxopen", "random.shulkerboxclosed"),
            ("silver_shulker_box", "random.shulkerboxopen", "random.shulkerboxclosed"),
            ("light_blue_shulker_box", "random.shulkerboxopen", "random.shulkerboxclosed"),
        ] {
            assert_eq!(edge_sound(name, true), Some(open), "{name} open");
            assert_eq!(edge_sound(name, false), Some(close), "{name} close");
            let prefixed = format!("minecraft:{name}");
            assert_eq!(edge_sound(&prefixed, true), Some(open), "{prefixed} open");
        }
    }

    #[test]
    fn every_shulker_colour_and_copper_variant_is_exact() {
        // Exhaustive, not sampled: a typo in the 19-name shulker list
        // or the 8-name copper list would otherwise stay silent.
        for colour in [
            "white", "orange", "magenta", "light_blue", "yellow", "lime",
            "pink", "gray", "light_gray", "cyan", "purple", "blue",
            "brown", "green", "red", "black",
        ] {
            let name = format!("{colour}_shulker_box");
            assert_eq!(edge_sound(&name, true), Some("random.shulkerboxopen"), "{name}");
            assert_eq!(edge_sound(&name, false), Some("random.shulkerboxclosed"), "{name}");
        }
        for copper in [
            "copper_chest", "exposed_copper_chest", "weathered_copper_chest",
            "oxidized_copper_chest", "waxed_copper_chest",
            "waxed_exposed_copper_chest", "waxed_weathered_copper_chest",
            "waxed_oxidized_copper_chest",
        ] {
            assert_eq!(edge_sound(copper, true), Some("random.chestopen"), "{copper}");
            assert_eq!(edge_sound(copper, false), Some("random.chestclosed"), "{copper}");
        }
        // Only the bare id (live caller) or `minecraft:`-namespaced
        // id is vanilla storage: a foreign namespace, a second
        // colon, or an empty namespace half is not the vanilla
        // chest and must not claim its lid sound.
        for name in [
            "custom:chest",
            "custom:shulker_box",
            "minecraft:minecraft:chest",
            "minecraft:chest:extra",
            ":chest",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
    }

    #[test]
    fn non_storage_and_lookalike_names_get_no_sound() {
        for name in [
            "",
            "minecraft:",
            "chest:",
            "chest_minecart",
            "minecraft:chest_minecart",
            "plaid_shulker_box",
            "fake_copper_chest",
            "Chest",
            "hopper",
            "dispenser",
            // Barrel sound is the animations LevelSoundEvent
            // cue, never a PlaySound name from this table.
            "barrel",
            "minecraft:barrel",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
    }

    #[test]
    fn state_suffixed_storage_names_keep_their_lid_sound() {
        // The tree's snapshot-name form carries block states
        // (`minecraft:chest[facing_direction=2]`); the suffix
        // does not change the lid, so it must not silence it.
        for (name, open, close) in [
            (
                "minecraft:chest[facing_direction=2]",
                "random.chestopen",
                "random.chestclosed",
            ),
            (
                "trapped_chest[facing_direction=3]",
                "random.chestopen",
                "random.chestclosed",
            ),
            (
                "minecraft:ender_chest[facing_direction=0]",
                "random.enderchestopen",
                "random.enderchestclosed",
            ),
            (
                "minecraft:undyed_shulker_box[facing_direction=1]",
                "random.shulkerboxopen",
                "random.shulkerboxclosed",
            ),
            (
                "waxed_oxidized_copper_chest[facing_direction=2]",
                "random.chestopen",
                "random.chestclosed",
            ),
            // Several distinct properties are still one
            // well-formed suffix.
            (
                "minecraft:chest[facing_direction=2,open_bit=1]",
                "random.chestopen",
                "random.chestclosed",
            ),
            // A word value (`facing=north`, the Java mirror
            // state) is as well-formed as a numeric one.
            (
                "minecraft:chest[facing=north]",
                "random.chestopen",
                "random.chestclosed",
            ),
            // State keys may carry the `minecraft:` prefix the
            // tree's state tables also emit (the spelling
            // `block_entity_ticks` accepts): the prefix is part
            // of the same state name, so it must not silence
            // the lid either — alone or beside a bare key.
            (
                "minecraft:chest[minecraft:facing_direction=2]",
                "random.chestopen",
                "random.chestclosed",
            ),
            (
                "minecraft:undyed_shulker_box[minecraft:facing_direction=1,open_bit=1]",
                "random.shulkerboxopen",
                "random.shulkerboxclosed",
            ),
            // One space after each comma (the embedded-state
            // spelling `block_landing`/`living_fall` trim for
            // and `block_entity_ticks` accepts) keeps the lid
            // sound, incl. a prefixed key after the space
            // (regression: the space failed validation here
            // while the same name kept its ticker, so the lid
            // silently never sounded).
            (
                "minecraft:chest[facing_direction=2, waterlogged=false]",
                "random.chestopen",
                "random.chestclosed",
            ),
            (
                "minecraft:chest[facing_direction=2, minecraft:waterlogged=false]",
                "random.chestopen",
                "random.chestclosed",
            ),
        ] {
            assert_eq!(edge_sound(name, true), Some(open), "{name} open");
            assert_eq!(edge_sound(name, false), Some(close), "{name} close");
        }
        // A suffix never rescues a foreign/lookalike id, a
        // malformed suffix is not a name this server emits, and
        // the barrel stays cue-owned even state-suffixed.
        for name in [
            "custom:chest[facing_direction=2]",
            "plaid_shulker_box[facing_direction=1]",
            "minecraft:chest[]",
            "minecraft:chest[facing]",
            "minecraft:chest[facing_direction=]",
            "minecraft:chest[=2]",
            "minecraft:chest[facing_direction=2]extra",
            "minecraft:chest[[facing_direction=2]]",
            "minecraft:chest[facing_direction=2][open_bit=1]",
            // A duplicated property (same or different value,
            // adjacent or not) is malformed: the registry
            // parser rejects it, so it proves no block state
            // whose lid could sound.
            "minecraft:chest[facing_direction=2,facing_direction=2]",
            "minecraft:chest[facing_direction=2,facing_direction=3]",
            "minecraft:chest[facing_direction=2,open_bit=1,facing_direction=3]",
            // The prefixed spelling is the same property, so
            // repeating it across spellings (either order) is
            // the same duplicated-property malformation; a
            // foreign or doubled prefix is no state name at all.
            "minecraft:chest[facing_direction=2,minecraft:facing_direction=3]",
            "minecraft:chest[minecraft:facing_direction=2,facing_direction=2]",
            "minecraft:chest[custom:facing_direction=2]",
            "minecraft:chest[minecraft:minecraft:facing_direction=2]",
            // A digit-/underscore-led state name, or a value
            // that is neither a number nor a word, is no
            // registry spelling (the same rule
            // `block_entity_ticks` applies): it proves no
            // block state whose lid could sound.
            "minecraft:chest[2facing_direction=2]",
            "minecraft:chest[_facing_direction=2]",
            "minecraft:chest[facing_direction=2a]",
            "minecraft:chest[facing_direction=_north]",
            // The one-space spelling gains a duplicated key
            // nothing (either prefix spelling), and any other
            // whitespace (a second space, one after `[` or
            // before `]`, around `=`) is no registry spelling.
            "minecraft:chest[facing_direction=2, facing_direction=3]",
            "minecraft:chest[facing_direction=2, minecraft:facing_direction=2]",
            "minecraft:chest[facing_direction=2,  waterlogged=false]",
            "minecraft:chest[ facing_direction=2]",
            "minecraft:chest[facing_direction=2 ]",
            "minecraft:chest[facing_direction =2]",
            "minecraft:chest[facing_direction= 2]",
            "minecraft:barrel[open_bit=1]",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
    }

    #[test]
    fn long_state_suffix_crossing_stack_seen_set_still_validates() {
        // Regression for the bounded stack seen set: a
        // well-formed long suffix still sounds, and a duplicate
        // that only appears late (here repeating the first
        // property in its prefixed spelling) is still rejected,
        // not waved through once many keys are seen.
        let distinct: Vec<String> =
            (0..12).map(|i| format!("state_{i}=1")).collect();
        let name = format!("minecraft:chest[{}]", distinct.join(","));
        assert_eq!(edge_sound(&name, true), Some("random.chestopen"));
        assert_eq!(edge_sound(&name, false), Some("random.chestclosed"));

        let duplicated = format!(
            "minecraft:chest[{},minecraft:state_0=2]",
            distinct.join(",")
        );
        assert_eq!(edge_sound(&duplicated, true), None);
        assert_eq!(edge_sound(&duplicated, false), None);

        // A duplicate of the last property is rejected too.
        let duplicated_last = format!(
            "minecraft:chest[{},state_11=2]",
            distinct.join(",")
        );
        assert_eq!(edge_sound(&duplicated_last, true), None);
        assert_eq!(edge_sound(&duplicated_last, false), None);

        // State-count boundary (the same 64 bound
        // `block_entity_ticks` applies): 64 distinct keys —
        // far beyond any vanilla block — still validate, and
        // a 65th state is no registry spelling, so it gets no
        // sound instead of an unbounded quadratic duplicate
        // scan over a corrupt suffix. A duplicate of the 64th
        // key is likewise rejected, never waved through at
        // the boundary.
        let at_bound: Vec<String> =
            (0..64).map(|i| format!("state_{i}=1")).collect();
        let name = format!("minecraft:chest[{}]", at_bound.join(","));
        assert_eq!(edge_sound(&name, true), Some("random.chestopen"));
        assert_eq!(edge_sound(&name, false), Some("random.chestclosed"));

        let over_bound = format!(
            "minecraft:chest[{},state_64=1]",
            at_bound.join(",")
        );
        assert_eq!(edge_sound(&over_bound, true), None);
        assert_eq!(edge_sound(&over_bound, false), None);

        let duplicated_at_bound = format!(
            "minecraft:chest[{},minecraft:state_63=2]",
            at_bound.join(",")
        );
        assert_eq!(edge_sound(&duplicated_at_bound, true), None);
        assert_eq!(edge_sound(&duplicated_at_bound, false), None);
    }

    #[test]
    fn non_storage_id_is_rejected_before_its_suffix() {
        // Regression for classifying the bare id before the
        // suffix walk: a non-storage, foreign, lookalike, or
        // PascalCase id stays `None` whatever suffix it
        // carries — well-formed, malformed, duplicated,
        // over the 64-state bound, or unterminated — exactly
        // as when the suffix was validated first. A storage
        // id still pays the walk, so its malformed or
        // unterminated suffix still silences it.
        let long_suffix: Vec<String> =
            (0..65).map(|i| format!("state_{i}=1")).collect();
        let long_suffix = long_suffix.join(",");
        for name in [
            "stone[facing_direction=2]".to_string(),
            "minecraft:stone[facing_direction=2,facing_direction=3]"
                .to_string(),
            "custom:chest[facing_direction=2]".to_string(),
            "plaid_shulker_box[facing_direction=1]".to_string(),
            "Chest[facing_direction=2]".to_string(),
            "barrel[open_bit=1]".to_string(),
            format!("stone[{long_suffix}]"),
            format!("custom:chest[{long_suffix}]"),
            "stone[".to_string(),
            "stone[facing_direction=2".to_string(),
            "[facing_direction=2]".to_string(),
        ] {
            assert_eq!(edge_sound(&name, true), None, "{name} open");
            assert_eq!(edge_sound(&name, false), None, "{name} close");
        }
        for name in [
            "chest[",
            "chest[facing_direction=2",
            "minecraft:ender_chest[]",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
        assert_eq!(
            edge_sound("chest[facing_direction=2]", true),
            Some("random.chestopen")
        );
    }

    #[test]
    fn live_caller_names_and_group_extremes_survive_reorder() {
        // Regression for ordering the classification groups by
        // the live caller (chest family, ender, then the
        // 19-name shulker list): the four names production
        // passes and the first/last name of every group keep
        // their exact sound on both edges, with and without a
        // state suffix, and a lookalike still gets none.
        for (name, open, close) in [
            ("chest", "random.chestopen", "random.chestclosed"),
            ("trapped_chest", "random.chestopen", "random.chestclosed"),
            ("ender_chest", "random.enderchestopen", "random.enderchestclosed"),
            ("shulker_box", "random.shulkerboxopen", "random.shulkerboxclosed"),
            (
                "waxed_oxidized_copper_chest",
                "random.chestopen",
                "random.chestclosed",
            ),
            (
                "black_shulker_box",
                "random.shulkerboxopen",
                "random.shulkerboxclosed",
            ),
        ] {
            assert_eq!(edge_sound(name, true), Some(open), "{name} open");
            assert_eq!(edge_sound(name, false), Some(close), "{name} close");
            let suffixed = format!("minecraft:{name}[facing_direction=2]");
            assert_eq!(edge_sound(&suffixed, true), Some(open), "{suffixed}");
            let malformed = format!("minecraft:{name}[]");
            assert_eq!(edge_sound(&malformed, true), None, "{malformed}");
        }
        assert_eq!(edge_sound("plaid_shulker_box", true), None);
        assert_eq!(edge_sound("fake_copper_chest", true), None);

        // Regression for checking the 64-state bound before
        // validating a pair: a 65th pair is rejected whatever
        // it holds — an arbitrarily long key, an arbitrarily
        // long value, or no `=` at all — while exactly 64
        // states still sound.
        let at_bound: Vec<String> =
            (0..64).map(|i| format!("state_{i}=1")).collect();
        let at_bound = at_bound.join(",");
        assert_eq!(
            edge_sound(&format!("minecraft:chest[{at_bound}]"), true),
            Some("random.chestopen")
        );
        for extra in [
            format!("state_{}=1", "a".repeat(4096)),
            format!("state_64={}", "1".repeat(4096)),
            "a".repeat(4096),
        ] {
            let name = format!("minecraft:chest[{at_bound},{extra}]");
            assert_eq!(edge_sound(&name, true), None, "65th pair");
            assert_eq!(edge_sound(&name, false), None, "65th pair");
        }
    }

    #[test]
    fn bare_live_names_fast_path_agrees_with_general_path() {
        // Regression for the exact bare-name fast path: the four
        // live spellings must return the same sound as the same
        // blocks classified by the general path (namespaced and
        // state-suffixed forms), on both edges, so the duplicated
        // names in the two paths cannot drift apart. Near misses
        // that share a prefix or length with a live name must
        // fall through and still get no sound, and a malformed
        // suffix on a live name must still silence it (the fast
        // path matches the whole string, never a prefix).
        for (name, open, close) in [
            ("chest", "random.chestopen", "random.chestclosed"),
            ("trapped_chest", "random.chestopen", "random.chestclosed"),
            ("ender_chest", "random.enderchestopen", "random.enderchestclosed"),
            ("shulker_box", "random.shulkerboxopen", "random.shulkerboxclosed"),
        ] {
            assert_eq!(edge_sound(name, true), Some(open), "{name} open");
            assert_eq!(edge_sound(name, false), Some(close), "{name} close");
            let namespaced = format!("minecraft:{name}");
            assert_eq!(edge_sound(&namespaced, true), Some(open), "{namespaced}");
            assert_eq!(edge_sound(&namespaced, false), Some(close), "{namespaced}");
            let suffixed = format!("{name}[facing_direction=2]");
            assert_eq!(edge_sound(&suffixed, true), Some(open), "{suffixed}");
            assert_eq!(edge_sound(&suffixed, false), Some(close), "{suffixed}");
            let malformed = format!("{name}[]");
            assert_eq!(edge_sound(&malformed, true), None, "{malformed}");
            assert_eq!(edge_sound(&malformed, false), None, "{malformed}");
        }
        for name in [
            "chest ",
            " chest",
            "chests",
            "trapped_chest ",
            "traped_chest",
            "ender_chestt",
            "ender_chest\n",
            "shulker_boxx",
            "shulker_boy",
            "shulkerbox",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name:?} open");
            assert_eq!(edge_sound(name, false), None, "{name:?} close");
        }
    }

    #[test]
    fn empty_or_second_colon_bare_half_still_gets_no_sound() {
        // Regression for dropping the redundant
        // `!bare.is_empty() && !bare.contains(':')` guard scan:
        // an empty namespaced half or one carrying a second
        // `:` must still be rejected by the exact storage
        // classification — with or without a state suffix, on
        // both edges — while a well-formed namespaced storage
        // name still sounds.
        for name in [
            "minecraft:",
            "minecraft:[facing_direction=2]",
            "minecraft:minecraft:chest",
            "minecraft:minecraft:chest[facing_direction=2]",
            "minecraft:chest:extra",
            "minecraft:chest:extra[facing_direction=2]",
            "minecraft::chest",
            "minecraft::chest[facing_direction=2]",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
        assert_eq!(
            edge_sound("minecraft:chest[facing_direction=2]", true),
            Some("random.chestopen")
        );
        assert_eq!(
            edge_sound("minecraft:chest[facing_direction=2]", false),
            Some("random.chestclosed")
        );
    }

    #[test]
    fn overlong_id_rejected_without_losing_bound_names() {
        // Regression for the bounded id scan: the longest
        // accepted id (`minecraft:` plus
        // `waxed_weathered_copper_chest`) still sounds with
        // and without a suffix — suffixed, its `[` sits
        // exactly at the bound, so an off-by-one bound would
        // silence it — and a long suffix on a short id (total
        // length far past the bound, `[` well within it)
        // still sounds on both edges.
        for name in [
            "minecraft:waxed_weathered_copper_chest",
            "minecraft:waxed_weathered_copper_chest[facing_direction=2]",
            "waxed_weathered_copper_chest[facing_direction=2]",
            "minecraft:chest[facing_direction=2,open_bit=1,waterlogged=false]",
        ] {
            assert_eq!(
                edge_sound(name, true),
                Some("random.chestopen"),
                "{name} open"
            );
            assert_eq!(
                edge_sound(name, false),
                Some("random.chestclosed"),
                "{name} close"
            );
        }
        // An id past the bound gets no sound whatever suffix
        // it carries: one byte past it, arbitrarily long with
        // no suffix or a late one, under a huge foreign
        // namespace, or multibyte (the bounded byte scan and
        // the `[` split must not panic on a char boundary).
        for name in [
            "minecraft:waxed_weathered_copper_chests".to_string(),
            "minecraft:waxed_weathered_copper_chests[facing_direction=2]"
                .to_string(),
            "a".repeat(4096),
            format!("{}[facing_direction=2]", "a".repeat(4096)),
            format!("custom:{}[facing_direction=2]", "a".repeat(4096)),
            format!("minecraft:{}[facing_direction=2]", "a".repeat(4096)),
            "é".repeat(64),
            format!("{}[facing_direction=2]", "é".repeat(64)),
        ] {
            assert_eq!(edge_sound(&name, true), None, "{name} open");
            assert_eq!(edge_sound(&name, false), None, "{name} close");
        }
        // Multibyte bytes inside the suffix of a real storage
        // id (`[` within the bound) still reach validation
        // and are rejected there, never a slicing panic.
        let name = format!("minecraft:chest[{}=1]", "é".repeat(32));
        assert_eq!(edge_sound(&name, true), None);
        assert_eq!(edge_sound(&name, false), None);
    }

    #[test]
    fn duplicated_state_rejected_whatever_value_it_carries() {
        // Regression for checking the duplicate before
        // validating the value: a repeated property (bare or
        // `minecraft:`-prefixed spelling) is rejected even
        // when its value is arbitrarily long or malformed,
        // on both edges, while a distinct property beside it
        // still sounds — the reorder must not wave a
        // duplicate through or silence a well-formed suffix.
        for name in [
            format!(
                "minecraft:chest[facing_direction=2,facing_direction={}]",
                "1".repeat(4096)
            ),
            format!(
                "minecraft:chest[facing_direction=2,minecraft:facing_direction={}]",
                "a".repeat(4096)
            ),
            "minecraft:chest[facing_direction=2,facing_direction=2a]"
                .to_string(),
        ] {
            assert_eq!(edge_sound(&name, true), None, "duplicate open");
            assert_eq!(edge_sound(&name, false), None, "duplicate close");
        }
        assert_eq!(
            edge_sound("minecraft:chest[facing_direction=2,open_bit=1]", true),
            Some("random.chestopen")
        );
        assert_eq!(
            edge_sound("minecraft:chest[facing_direction=2,open_bit=1]", false),
            Some("random.chestclosed")
        );
    }

    #[test]
    fn duplicated_long_key_rejected_and_invalid_key_still_rejected() {
        // Regression for checking the duplicate before
        // `word_ok(k)` (and for the single-pass `word_ok`):
        // a repeated arbitrarily long key — bare or
        // `minecraft:`-prefixed spelling — is rejected on
        // both edges, distinct long keys still sound, and a
        // non-duplicate invalid key after a seen key (empty,
        // digit-led, or invalid only in a later byte, the
        // cases that now pay the bounded duplicate scan
        // before `word_ok` rejects them) still gets no
        // sound. A one-byte key/value pins the single-pass
        // first-byte check at its boundary.
        let long_key = "a".repeat(4096);
        let other_long_key = format!("b{}", "a".repeat(4095));
        for name in [
            format!("minecraft:chest[{long_key}=1,{long_key}=2]"),
            format!("minecraft:chest[minecraft:{long_key}=1,{long_key}=2]"),
            format!("minecraft:chest[{long_key}=1,minecraft:{long_key}=2]"),
        ] {
            assert_eq!(edge_sound(&name, true), None, "duplicate long key");
            assert_eq!(edge_sound(&name, false), None, "duplicate long key");
        }
        let distinct = format!("minecraft:chest[{long_key}=1,{other_long_key}=2]");
        assert_eq!(edge_sound(&distinct, true), Some("random.chestopen"));
        assert_eq!(edge_sound(&distinct, false), Some("random.chestclosed"));
        for name in [
            "minecraft:chest[state_0=1,=2]",
            "minecraft:chest[state_0=1,2bad=2]",
            "minecraft:chest[state_0=1,_bad=2]",
            "minecraft:chest[state_0=1,bad!=2]",
            "minecraft:chest[state_0=1,Bad=2]",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
        assert_eq!(
            edge_sound("minecraft:chest[a=b]", true),
            Some("random.chestopen")
        );
        assert_eq!(
            edge_sound("minecraft:chest[a=1]", false),
            Some("random.chestclosed")
        );
    }

    #[test]
    fn opposite_limit_cells_never_fake_a_pair() {
        // Regression for deciding adjacency with `checked_sub`
        // instead of a widened i64 Manhattan distance: cells
        // at opposite coordinate limits differ by far more
        // than one, so they must stay unpaired on both axes
        // and in both orders — a wrapping i32 difference
        // would alias that gap to `-1`/`1` and move the sound
        // half a block toward a partner across the world.
        // A real neighbour at the same limits still pairs.
        for (first, other) in [
            (
                BlockPos::new(i32::MIN, 64, 0),
                BlockPos::new(i32::MAX, 64, 0),
            ),
            (
                BlockPos::new(i32::MAX, 64, 0),
                BlockPos::new(i32::MIN, 64, 0),
            ),
            (
                BlockPos::new(0, 64, i32::MIN),
                BlockPos::new(0, 64, i32::MAX),
            ),
            (
                BlockPos::new(0, 64, i32::MAX),
                BlockPos::new(0, 64, i32::MIN),
            ),
            // One axis adjacent, the other across the world:
            // still no pair.
            (
                BlockPos::new(i32::MIN, 64, 0),
                BlockPos::new(i32::MIN + 1, 64, i32::MAX),
            ),
        ] {
            assert_eq!(
                chest_center(first, Some(other)),
                [
                    f64::from(first.x) + 0.5,
                    64.5,
                    f64::from(first.z) + 0.5
                ],
                "{first:?} {other:?}"
            );
        }
        assert_eq!(
            chest_center(
                BlockPos::new(i32::MIN, 64, i32::MAX),
                Some(BlockPos::new(i32::MIN + 1, 64, i32::MAX)),
            ),
            [f64::from(i32::MIN) + 1.0, 64.5, f64::from(i32::MAX) + 0.5]
        );
    }

    #[test]
    fn x_difference_decides_before_z_is_considered() {
        // Regression for deciding adjacency on the x
        // difference first (z difference computed only in
        // the `dx == 0` arm, plain z equality for
        // `dx == ±1`): z adjacency alone must never pair
        // when dx is a gap or overflows, an x neighbour
        // with a different z must never pair, and a shared
        // x with a z gap/overflow must never pair — while
        // the four real neighbours still do.
        let first = BlockPos::new(10, 64, -10);
        for other in [
            // dx is a gap; dz adjacent or zero.
            BlockPos::new(12, 64, -9),
            BlockPos::new(8, 64, -11),
            BlockPos::new(12, 64, -10),
            // dx = ±1 but z differs (diagonal / far).
            BlockPos::new(11, 64, -9),
            BlockPos::new(9, 64, -11),
            BlockPos::new(11, 64, i32::MAX),
            // dx = 0 but dz is a gap.
            BlockPos::new(10, 64, -8),
            BlockPos::new(10, 64, -12),
        ] {
            assert_eq!(
                chest_center(first, Some(other)),
                [10.5, 64.5, -9.5],
                "{other:?}"
            );
        }
        // dx overflows (`checked_sub` is `None`) with dz
        // adjacent, and dx = 0 with dz overflowing: both
        // stay unpaired in either order.
        for (a, b) in [
            (
                BlockPos::new(i32::MIN, 64, 0),
                BlockPos::new(i32::MAX, 64, 1),
            ),
            (
                BlockPos::new(i32::MAX, 64, 1),
                BlockPos::new(i32::MIN, 64, 0),
            ),
            (
                BlockPos::new(0, 64, i32::MIN),
                BlockPos::new(0, 64, i32::MAX),
            ),
        ] {
            assert_eq!(
                chest_center(a, Some(b)),
                [f64::from(a.x) + 0.5, 64.5, f64::from(a.z) + 0.5],
                "{a:?} {b:?}"
            );
        }
        // The four accepted neighbours are unchanged.
        for (other, expected) in [
            (BlockPos::new(11, 64, -10), [11.0, 64.5, -9.5]),
            (BlockPos::new(9, 64, -10), [10.0, 64.5, -9.5]),
            (BlockPos::new(10, 64, -9), [10.5, 64.5, -9.0]),
            (BlockPos::new(10, 64, -11), [10.5, 64.5, -10.0]),
        ] {
            assert_eq!(chest_center(first, Some(other)), expected, "{other:?}");
        }
    }

    #[test]
    fn state_value_classes_keep_their_exact_boundary() {
        // Regression for dispatching `value_ok` on the first
        // byte (word vs number) instead of trying `word_ok`
        // then an all-digits scan: the accepted union must
        // not move. A word may carry digits/underscores
        // after its first letter; a number is digits only,
        // so a digit-led value with a letter or underscore
        // tail, an underscore/uppercase-led value, and an
        // empty value all stay malformed, on both edges.
        for name in [
            "minecraft:chest[facing=north2]",
            "minecraft:chest[facing=north_west]",
            "minecraft:chest[open_bit=0]",
            "minecraft:chest[age=123456]",
            "minecraft:chest[a=z9_]",
        ] {
            assert_eq!(edge_sound(name, true), Some("random.chestopen"), "{name}");
            assert_eq!(edge_sound(name, false), Some("random.chestclosed"), "{name}");
        }
        for name in [
            "minecraft:chest[facing=2north]",
            "minecraft:chest[age=12a]",
            "minecraft:chest[age=1_2]",
            "minecraft:chest[facing=_north]",
            "minecraft:chest[facing=North]",
            "minecraft:chest[facing=]",
            "minecraft:chest[facing=-1]",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
    }

    #[test]
    fn namespace_prefix_strip_keeps_exact_id_rule() {
        // Regression for stripping `minecraft:` instead of
        // scanning for the first `:` and rejecting a foreign
        // namespace there: an `m`-led bare name must not be
        // mangled by the strip, its namespaced and suffixed
        // forms still sound, and every id that keeps a colon
        // after the strip — foreign, doubled, near-miss
        // prefix, trailing colon — still gets no sound on
        // either edge, suffixed or not.
        for name in [
            "magenta_shulker_box",
            "minecraft:magenta_shulker_box",
            "minecraft:magenta_shulker_box[facing_direction=2]",
            "magenta_shulker_box[facing_direction=2]",
        ] {
            assert_eq!(
                edge_sound(name, true),
                Some("random.shulkerboxopen"),
                "{name} open"
            );
            assert_eq!(
                edge_sound(name, false),
                Some("random.shulkerboxclosed"),
                "{name} close"
            );
        }
        for name in [
            "minecraft",
            "minecraftx:chest",
            "minecraf:chest",
            "m:chest",
            "minecraft:chest:",
            "minecraft:minecraft:magenta_shulker_box",
            "custom:magenta_shulker_box",
            "minecraftx:magenta_shulker_box[facing_direction=2]",
            "custom:chest[facing_direction=2]",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
    }

    #[test]
    fn over_bound_tail_rejected_at_the_comma_after_64th_pair() {
        // Regression for walking pairs manually instead of
        // `states.split(',')`: the comma after the 64th pair
        // alone decides the bound, so whatever tail follows
        // it — an arbitrarily long run with no comma or `=`
        // (which the split iterator scanned in full before
        // yielding the 65th pair), a well-formed 65th pair,
        // or nothing at all after a trailing comma — is
        // rejected on both edges, while exactly 64 pairs
        // with no trailing comma still sound. Below the
        // bound the manual walk keeps `split(',')`
        // boundaries: a trailing or leading comma still
        // yields its empty pair and gets no sound.
        let at_bound: Vec<String> =
            (0..64).map(|i| format!("state_{i}=1")).collect();
        let at_bound = at_bound.join(",");
        assert_eq!(
            edge_sound(&format!("minecraft:chest[{at_bound}]"), true),
            Some("random.chestopen")
        );
        for tail in [
            "a".repeat(8192),
            format!("state_64={}", "1".repeat(8192)),
            "state_64=1".to_string(),
            String::new(),
        ] {
            let name = format!("minecraft:chest[{at_bound},{tail}]");
            assert_eq!(edge_sound(&name, true), None, "65th tail open");
            assert_eq!(edge_sound(&name, false), None, "65th tail close");
        }
        for name in [
            "minecraft:chest[facing_direction=2,]",
            "minecraft:chest[,facing_direction=2]",
            "minecraft:chest[facing_direction=2,,open_bit=1]",
        ] {
            assert_eq!(edge_sound(name, true), None, "{name} open");
            assert_eq!(edge_sound(name, false), None, "{name} close");
        }
        assert_eq!(
            edge_sound(
                "minecraft:chest[facing_direction=2, open_bit=1]",
                true
            ),
            Some("random.chestopen")
        );
    }
}

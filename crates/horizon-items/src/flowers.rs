//! The suspicious stew effect of each flower block: `FlowerBlock`'s
//! `suspiciousStewEffects`, built by `FlowerBlock.makeEffectList` as
//! `Entry(effect, Mth.floor(seconds * 20))`. The effect belongs to the block,
//! not to the item's components (`SuspiciousEffectHolder.tryGet`), so a brown
//! mooshroom fed a flower stores the same entry a crafted stew carries.
//!
//! In `Blocks`'s constructor order: the classic flowers first,
//! then `torchflower` (1.20), the eyeblossoms (1.21.4) and
//! `golden_dandelion` (26.1) last -- not grouped by effect, so
//! the stew recipe rows crafting derives from this table
//! register in vanilla order. `wither_rose` is a `WitherRoseBlock` and
//! the eyeblossoms take their values from `EyeblossomBlock.Type`; all three
//! reach `FlowerBlock`'s constructor, so all are suspicious effect holders.
//!
//! Bedrock status: live in `src/`, single owner of the flower
//! set, the 1.21.50 boundary and the aux carrier — no local
//! duplicate remains. Stew crafting
//! (`src/crafting.rs::suspicious_stew_effect`,
//! `stew_craft_flowers`) and stew eating
//! (`src/items.rs::suspicious_stew_effect`) both resolve
//! through [`bedrock_stew_effect`]/[`bedrock_stew_flower`]
//! (crafting's own post-1.21.50 constant and boundary copy
//! are deleted); [`canonical_stew_flower`] is read by
//! brown-mooshroom feeding
//! (`src/mob_passive.rs::mooshroom_stew_flower`, which
//! excludes [`STEW_POST_12150_FLOWER`] by reference, not a
//! restated literal; its hand-listed flower match is
//! deleted), called in production by
//! `src/entities.rs::interact_mob`: feeding stores the flower,
//! and the bowl then yields suspicious stew carrying
//! [`stew_flower_aux`] as stack meta plus the server flower
//! carrier (so poppy aux 0 also resolves at eat time); a
//! flowerless/red mooshroom yields plain mushroom stew. The Bedrock aux carrier below
//! (`STEW_AUX_FLOWERS`, [`stew_aux_flower`], [`stew_flower_aux`],
//! [`stew_aux_effect`]) replaced the hand-listed copy in
//! `src/items.rs` (`SUSPICIOUS_STEW_AUX_FLOWERS` + the three
//! `suspicious_stew_*_aux*` functions, deleted): stew eating
//! (`consumable_plan_with_flower`) resolves the full aux
//! range 0..=12 through [`stew_aux_effect`], creative-variant
//! naming through [`stew_aux_flower`], and crafting sets the
//! output stack meta through [`stew_flower_aux`]
//! (`src/crafting.rs::match_grid` and
//! `plan_recipe_book_craft`). The server passes the held
//! stack's real meta at eat completion, so every aux
//! resolves there, aux 0 (poppy) included: vanilla has no
//! plain suspicious stew for meta 0 to mean, and the
//! side-map flower of a crafted poppy stew resolves to the
//! same night-vision effect. Nothing here is
//! phone-verified. The Bedrock-boundary name parse
//! (`bedrock_candidate`: bare short or exact `minecraft:`
//! id only, the prefix verified by `verify_prefix` only
//! on a holder/aux hit at every entry point —
//! [`canonical_stew_flower`], [`stew_flower_aux`],
//! [`bedrock_stew_flower`] and [`bedrock_stew_effect`]
//! alike) is likewise one definition,
//! not restated per entry point.
//!
//! Visibility audit (grep of `src/` + `crates/`, this file
//! excluded): every `pub` surface below has a non-test
//! production caller in `src/` (the root crate, across the
//! crate boundary from `horizon-items`), so none is
//! vendored-only and none is demoted: plain `pub` is
//! required — `pub(crate)` or private would not reach those
//! callers — and demoting any would break its caller, which
//! is the compile enforcement. [`FLOWER_STEW_EFFECTS`]
//! and [`bedrock_stew_flower`] are read by
//! `src/crafting.rs::stew_craft_flowers`;
//! [`canonical_stew_flower`] and [`STEW_POST_12150_FLOWER`]
//! by `src/mob_passive.rs::mooshroom_stew_flower`;
//! [`bedrock_stew_effect`] by `suspicious_stew_effect` in
//! both `src/crafting.rs` and `src/items.rs`;
//! [`stew_aux_flower`] by
//! `src/items.rs::creative_variant_name`;
//! [`stew_flower_aux`] by crafting's `match_grid` /
//! `plan_recipe_book_craft` and `src/entities.rs`'s
//! mooshroom-bowl path; [`stew_aux_effect`] by
//! `src/items.rs::consumable_plan_with_flower`. The
//! remaining helpers/table (`holder_dispatch`,
//! `holder_flower`, `canonical_from_short`,
//! `bedrock_candidate`, `verify_prefix`, `bedrock_holder`,
//! `bedrock_holder_item`, `STEW_AUX_FLOWERS`,
//! `STEW_AUX_EFFECTS`, `FLOWER_STEW_EFFECTS_ROWS`)
//! are already private (`stew_effect`, `holder`,
//! `holder_canonical`, `holder_effect`,
//! `canonical_short`, `bedrock_short`
//! and `is_tulip_colour` are test-only).
//! The module is
//! also re-exported by `crates/horizon-client-lib/src/lib.rs`
//! (`pub use horizon_items::{..., flowers, ...}`); that is
//! exposure, not a caller, and changes nothing above: the
//! `src/` production callers alone require plain `pub`.
//! Those callers are cross-crate, so the tiny production
//! entry points (and the private helpers they resolve
//! through) carry `#[inline]`: without it their MIR is not
//! exported and no caller crate can inline the length gate
//! / dispatch into its scan loop short of LTO, paying a
//! call per grid name probed instead.
pub const FLOWER_STEW_EFFECTS: [(&str, &str, i32); 17] = [
    ("minecraft:dandelion", "minecraft:saturation", 7),
    ("minecraft:poppy", "minecraft:night_vision", 100),
    ("minecraft:blue_orchid", "minecraft:saturation", 7),
    ("minecraft:allium", "minecraft:fire_resistance", 60),
    ("minecraft:azure_bluet", "minecraft:blindness", 220),
    ("minecraft:red_tulip", "minecraft:weakness", 140),
    ("minecraft:orange_tulip", "minecraft:weakness", 140),
    ("minecraft:white_tulip", "minecraft:weakness", 140),
    ("minecraft:pink_tulip", "minecraft:weakness", 140),
    ("minecraft:oxeye_daisy", "minecraft:regeneration", 140),
    ("minecraft:cornflower", "minecraft:jump_boost", 100),
    ("minecraft:wither_rose", "minecraft:wither", 140),
    ("minecraft:lily_of_the_valley", "minecraft:poison", 220),
    ("minecraft:torchflower", "minecraft:night_vision", 100),
    ("minecraft:open_eyeblossom", "minecraft:blindness", 220),
    ("minecraft:closed_eyeblossom", "minecraft:nausea", 140),
    ("minecraft:golden_dandelion", "minecraft:saturation", 7),
];

/// The one materialised copy of [`FLOWER_STEW_EFFECTS`] the
/// production dispatches return rows from. The table itself
/// stays a `pub const` (callers derive recipe order from it
/// in const contexts), but a `const` has no single address:
/// each `&FLOWER_STEW_EFFECTS[i]` use site may materialise
/// its own 17-row copy for the reference to point into, on
/// every holder/aux probe. This `static` is initialised
/// from that same const -- one definition, no second listing
/// to drift -- and guarantees the dispatches below hand out
/// `&'static` rows of one read-only table instead.
/// `dispatch_rows_are_the_one_static_table` pins the row
/// identity by pointer, which the const form could not.
static FLOWER_STEW_EFFECTS_ROWS: [(&str, &str, i32); 17] =
    FLOWER_STEW_EFFECTS;

/// `SuspiciousEffectHolder.tryGet(item)` for a flower's item: its one entry,
/// as (effect id, ticks). Exact namespaced-id match only, mirroring
/// Horizon's registry-identity lookup: bare names (`poppy`), the generic
/// Bedrock `tulip`, and tall flowers (`sunflower`, …) are `None` here —
/// canonicalising those is [`bedrock_stew_flower`]'s job in this
/// file (the one boundary `src/crafting.rs`/`src/items.rs` resolve
/// through), and it relies on this staying exact. Every effect id
/// is `minecraft:`-namespaced and every duration positive.
/// Test-only: production resolves the effect in the same
/// single holder lookup that canonicalises
/// ([`bedrock_stew_effect`]), so this exact-identity form
/// remains as the tests' reference definition.
#[cfg(test)]
fn stew_effect(item: &str) -> Option<(&'static str, i32)> {
    holder_effect(item.strip_prefix("minecraft:")?)
}

/// The one [`FLOWER_STEW_EFFECTS`] lookup, by short flower name,
/// Bedrock folds included: [`canonical_stew_flower`] and
/// [`bedrock_stew_effect`] resolve through it, so the table has
/// a single search definition instead of copies that could
/// drift (e.g. one gaining a fold the others lack). The aux
/// carrier dispatches on its own keys instead
/// ([`stew_flower_aux`] on the name, [`stew_aux_effect`] on
/// the aux number); tests derive both dispatches from this
/// table so they cannot silently desync from it.
///
/// Direct `match` dispatch into the table, not a linear scan:
/// the scan re-ran `strip_prefix("minecraft:")` on every row
/// it visited, and a non-holder name -- the common case when
/// crafting scans a grid's ingredient names for a stew
/// flower -- paid that for all 17 rows before answering
/// `None`. The dispatch keys on the first byte first, then
/// matches the whole name inside that byte's group: a flat
/// name match compiles to a length jump table with the
/// same-length candidates compared in sequence, and the
/// 11-byte group alone has six holders (`blue_orchid`,
/// `azure_bluet`, `white_tulip`, `oxeye_daisy`,
/// `wither_rose`, `torchflower`), so a non-holder of that
/// length (`cooked_beef`, after the prefix strip) paid up
/// to six full-width compares before answering `None`, and
/// the last holder in the group paid five failed compares
/// before its own. First-byte groups hold at most three
/// names, and inside a group the inner match's length
/// dispatch separates every name except
/// `white_tulip`/`wither_rose` -- the one pair sharing
/// both the first byte and the length (11), so that pair
/// alone still paid two candidate compares (`wither_rose`
/// after a failed `white_tulip` compare, and an 11-byte
/// `w` non-holder like `wheat_seeds` both). The `w` group
/// therefore keys on the second byte too (`h`/`i`), which
/// separates the pair before any candidate compare: every
/// probe now reaches at most one candidate compare, and a
/// name whose first byte starts no holder answers `None`
/// at the byte dispatch without any. The dispatch bytes
/// are only keys, never acceptance: the inner match still
/// compares the whole name, so a same-byte, same-length
/// near-miss is `None` exactly as before, pinned by
/// `first_byte_dispatch_never_accepts_on_the_byte_alone`
/// and `w_group_second_byte_dispatch_never_accepts_on_bytes_alone`.
/// The arms return the table rows themselves (the table's
/// constructor order, which stew recipe registration
/// derives from, is untouched);
/// `holder_dispatch_matches_table_exactly` derives its
/// expectations from [`FLOWER_STEW_EFFECTS`], so a row added
/// or reordered without its arm -- or filed under the
/// wrong first byte -- fails that test instead of
/// silently desyncing. The two Bedrock folds are arms of
/// this same dispatch (`tulip` sharing the red-tulip row,
/// `yellow_flower` the dandelion row), not a
/// `canonical_short` string match in front of it: every
/// canonical/craft/eat probe -- including each non-flower
/// grid name crafting's stew scan probes -- paid both
/// dispatches for the same name. The exact-identity form
/// the tests reference is `holder` below, which refuses
/// the folds; production never calls it.
///
/// The dispatch bytes are read by direct index, not
/// `first()?` / `get(1)`: every holder and fold name is
/// at least 5 bytes (`poppy` / `tulip` the shortest),
/// and every production caller reaches this dispatch
/// only through `bedrock_candidate`, whose length gate
/// returns no short name under 5 bytes -- the same
/// premise [`stew_flower_aux`]'s dispatch indexes on --
/// so both bytes provably exist and neither index needs
/// the `Option` construction and compare `first()?`
/// paid on every probe (each canonical/craft/eat scan
/// name) nor the one `get(1)` paid in the `w` group.
/// The dispatch itself carries no `len() < 5` guard:
/// that compare-and-branch ran at its entry on every
/// production probe, re-proving what the candidate
/// parse had already settled. The guarded form the
/// tests call directly with empty/truncated names is
/// `holder_canonical` below. Pinned by
/// `holder_dispatch_direct_byte_index_keeps_boundary`
/// and `holder_dispatch_skips_redundant_length_guard`,
/// which derive the 5-byte premise (table/folds and
/// the candidate parse alike) and every expected row.
#[inline]
fn holder_dispatch(
    short: &str,
) -> Option<&'static (&'static str, &'static str, i32)> {
    Some(match short.as_bytes()[0] {
        b'a' => match short {
            "allium" => &FLOWER_STEW_EFFECTS_ROWS[3],
            "azure_bluet" => &FLOWER_STEW_EFFECTS_ROWS[4],
            _ => return None,
        },
        b'b' => match short {
            "blue_orchid" => &FLOWER_STEW_EFFECTS_ROWS[2],
            _ => return None,
        },
        b'c' => match short {
            "cornflower" => &FLOWER_STEW_EFFECTS_ROWS[10],
            "closed_eyeblossom" => &FLOWER_STEW_EFFECTS_ROWS[15],
            _ => return None,
        },
        b'd' => match short {
            "dandelion" => &FLOWER_STEW_EFFECTS_ROWS[0],
            _ => return None,
        },
        b'g' => match short {
            "golden_dandelion" => &FLOWER_STEW_EFFECTS_ROWS[16],
            _ => return None,
        },
        b'l' => match short {
            "lily_of_the_valley" => &FLOWER_STEW_EFFECTS_ROWS[12],
            _ => return None,
        },
        b'o' => match short {
            "orange_tulip" => &FLOWER_STEW_EFFECTS_ROWS[6],
            "oxeye_daisy" => &FLOWER_STEW_EFFECTS_ROWS[9],
            "open_eyeblossom" => &FLOWER_STEW_EFFECTS_ROWS[14],
            _ => return None,
        },
        b'p' => match short {
            "poppy" => &FLOWER_STEW_EFFECTS_ROWS[1],
            "pink_tulip" => &FLOWER_STEW_EFFECTS_ROWS[8],
            _ => return None,
        },
        b'r' => match short {
            "red_tulip" => &FLOWER_STEW_EFFECTS_ROWS[5],
            _ => return None,
        },
        b't' => match short {
            "tulip" => &FLOWER_STEW_EFFECTS_ROWS[5],
            "torchflower" => &FLOWER_STEW_EFFECTS_ROWS[13],
            _ => return None,
        },
        b'w' => match short.as_bytes()[1] {
            b'h' => match short {
                "white_tulip" => &FLOWER_STEW_EFFECTS_ROWS[7],
                _ => return None,
            },
            b'i' => match short {
                "wither_rose" => &FLOWER_STEW_EFFECTS_ROWS[11],
                _ => return None,
            },
            _ => return None,
        },
        b'y' => match short {
            "yellow_flower" => &FLOWER_STEW_EFFECTS_ROWS[0],
            _ => return None,
        },
        _ => return None,
    })
}

/// [`holder_dispatch`] behind the `len() < 5` guard:
/// the form the tests call directly with empty and
/// truncated names, which production never reaches
/// (`bedrock_candidate` refuses those lengths at the
/// parse, before any dispatch). A shorter name can
/// match no arm -- every holder/fold name is at least
/// 5 bytes -- so the guard's `None` is the answer the
/// dispatch's whole-name match would give it. Test-only.
#[cfg(test)]
fn holder_canonical(
    short: &str,
) -> Option<&'static (&'static str, &'static str, i32)> {
    if short.len() < 5 {
        return None;
    }
    holder_dispatch(short)
}

/// Exact-identity holder lookup: `holder_canonical` minus
/// the two Bedrock fold arms, which are not holders and
/// answer `None` here. Test-only reference definition
/// (`stew_effect`, `holder_effect`, `is_tulip_colour`);
/// production resolves through the folded dispatch in one
/// match instead of paying a fold match plus this one.
#[cfg(test)]
fn holder(short: &str) -> Option<&'static (&'static str, &'static str, i32)> {
    match short {
        "tulip" | "yellow_flower" => None,
        _ => holder_canonical(short),
    }
}

/// The one holder -> stored-flower-id projection:
/// [`canonical_stew_flower`] resolves through it instead
/// of restating the row destructure. Its only caller
/// passes a `bedrock_candidate` short name (at least
/// 5 bytes), so it dispatches through the unguarded
/// [`holder_dispatch`].
#[inline]
fn holder_flower(short: &str) -> Option<&'static str> {
    holder_dispatch(short).map(|&(flower, _, _)| flower)
}

/// The one holder -> (effect, ticks) projection: the
/// tests' `stew_effect` resolves through it instead of
/// restating the row destructure ([`stew_aux_effect`]
/// indexes its aux-order table by the aux number).
/// Test-only, like `stew_effect` itself.
#[cfg(test)]
fn holder_effect(short: &str) -> Option<(&'static str, i32)> {
    holder(short).map(|&(_, effect, ticks)| (effect, ticks))
}

/// Canonical stored id of a suspicious-stew flower item, derived from
/// [`FLOWER_STEW_EFFECTS`] — the single flower-set definition a caller
/// storing a fed flower (brown mooshroom) should read instead of
/// hand-listing the set. Exact namespaced ids return themselves; the
/// Bedrock-boundary folds are generic `tulip` -> red tulip
/// and legacy Bedrock `yellow_flower` -> dandelion (the
/// pre-1.21.20 BDS dandelion id, still an alias at 1.21.50;
/// `blocks::bedrock_java_name`
/// harmonises it the same way), the same folds
/// [`bedrock_stew_flower`] applies for the
/// `src/crafting.rs`/`src/items.rs` boundary. Bare short names
/// resolve exactly as at every other boundary in this file
/// (craft/eat/aux all accept them, BDS's mooshroom equipment
/// filters name the flowers bare, and the aux carrier's own
/// names are bare, so they must round-trip through here);
/// feeding was the one boundary refusing them. Tall flowers,
/// non-effect flowers and foreign/doubled namespaces are
/// `None`. `golden_dandelion` is included (it is a Horizon holder);
/// excluding it as post-1.21.50 is the Bedrock caller's filter, exactly
/// as crafting already does.
#[inline]
pub fn canonical_stew_flower(item: &str) -> Option<&'static str> {
    // Prefix verified only on the holder hit, as at the
    // Bedrock entry points: a prefixed non-flower
    // (`minecraft:cooked_beef`) used to pay
    // `bedrock_short`'s 10-byte `strip_prefix` compare
    // before the dispatch refused its short name.
    let (short, unverified) = bedrock_candidate(item)?;
    let flower = canonical_from_short(short)?;
    verify_prefix(item, unverified)?;
    Some(flower)
}

/// The one canonicalisation core, by short flower name:
/// [`canonical_stew_flower`] (bare or prefixed) resolves
/// through it; the Bedrock entry points resolve the same
/// [`holder_dispatch`] dispatch through `bedrock_holder`,
/// which is that set minus [`STEW_POST_12150_FLOWER`], so
/// the Bedrock boundary cannot drift from canonical's
/// folds (e.g. canonical gaining a fold the craft/feed/eat
/// boundary silently lacks). The folds are arms of the
/// one dispatch this projects, so no separate fold match
/// runs first.
#[inline]
fn canonical_from_short(short: &str) -> Option<&'static str> {
    holder_flower(short)
}

/// The Bedrock-name folds as a name-to-name reference:
/// generic `tulip` has no Horizon holder of its own and
/// legacy Bedrock `yellow_flower` is the pre-1.21.20 BDS
/// dandelion id, still an alias at 1.21.50
/// (name-only unambiguous, unlike aux-carrying
/// `red_flower`, which stays refused). Production folds
/// in the [`holder_dispatch`] / [`stew_flower_aux`]
/// dispatch arms (one match per probe, not this match in
/// front of theirs); this stays as the tests' reference
/// definition, and
/// `aux_dispatches_agree_with_name_boundaries` plus
/// `first_byte_dispatch_never_accepts_on_the_byte_alone`
/// pin every dispatch form to the holders named here so
/// they cannot drift apart (e.g. one folding to a
/// different colour, or the aux carrier refusing a flower
/// the effect path accepts). Every other short name is
/// itself. Test-only.
#[cfg(test)]
fn canonical_short(short: &str) -> &str {
    match short {
        "tulip" => "red_tulip",
        "yellow_flower" => "dandelion",
        _ => short,
    }
}

/// The one post-1.21.50 stew flower: a Horizon holder, but not a
/// Bedrock 1.21.50 item, so no Bedrock boundary may craft, feed or
/// eat it. Single definition for that exclusion — callers must not
/// restate the name beside their own filter.
pub const STEW_POST_12150_FLOWER: &str = "minecraft:golden_dandelion";

/// The one Bedrock-boundary name parse, single definition:
/// the candidate short name plus whether an exact
/// `minecraft:` prefix still has to be verified before
/// that candidate may mint anything. Every entry point
/// ([`canonical_stew_flower`], [`stew_flower_aux`],
/// [`bedrock_stew_flower`] and [`bedrock_stew_effect`])
/// verifies it through `verify_prefix` only on a
/// holder/aux hit. No entry point restates
/// the namespace rule (copies could drift, e.g. one
/// accepting a foreign/doubled namespace another refuses,
/// minting an effect or aux for a non-vanilla item).
///
/// No separate empty/colon rejection scan: every dispatch
/// downstream of this parse (`holder_dispatch`'s arms,
/// folds included, and [`stew_flower_aux`]'s arms) matches
/// exact colon-free, non-empty literals only, so an empty
/// name or one still carrying a colon (`foo:poppy`,
/// `minecraft:minecraft:poppy`, `poppy:extra`) can match no
/// arm and already answers `None` at every entry point.
/// The old `short.contains(':')` check re-scanned the whole
/// short name on every boundary call -- including each
/// non-flower grid name crafting's stew scan probes --
/// only to refuse names the very next `match` refused
/// anyway; dropping it is semantics-identical for every
/// input, pinned by
/// `colon_names_refused_without_the_contains_scan`.
///
/// Exact length gate before any prefix work, answering
/// `None` for a name no accepted form can have. The
/// accepted short names (holders plus both folds) are
/// 5, 6, 9..=13 and 15..=18 bytes, so their prefixed
/// forms are 15, 16, 19..=23 and 25..=28. The old
/// range gate (bare 5..=18 or prefixed 15..=28) still
/// handed lengths 7, 8, 14 and 24 -- which are neither
/// a bare nor a prefixed accepted form -- to
/// `strip_prefix` and/or the downstream dispatch for a
/// certain `None`: crafting's stew scan probes every
/// grid ingredient name, and non-flowers of exactly
/// those lengths (`chicken`, `porkchop`,
/// `cooked_chicken`, `minecraft:beef`,
/// `minecraft:cooked_chicken`) paid that match (a call,
/// when the dispatch is not inlined into the caller)
/// before being refused. Those lengths are now refused
/// here, at the parse, and no accepted length pays a
/// prefix compare it cannot use: bare-only lengths skip
/// it entirely (17/18 included -- a prefixed 17/18-byte
/// name would strip to a 7/8-byte short no arm matches,
/// so it falls to the dispatch whole and its colon
/// refuses it there). The 15/16 overlap partitions on
/// the first byte: the bare holders of those lengths
/// (`open_eyeblossom` / `golden_dandelion`) never start
/// with `m`, and a prefixed form always does, so an
/// `m`-starting 15/16-byte name can only be the prefixed
/// `poppy` / `tulip` / `allium` form and any other can
/// only be bare -- no strip-with-bare-fallback. Lengths
/// 19..=23 / 25..=28 are too long to be bare, so their
/// candidate is likewise the suffix past byte 10, flagged
/// unverified. Slicing that suffix with `get(10..)` also
/// refuses a name whose byte 10 is not a char boundary:
/// an exact ASCII `minecraft:` prefix would make it one,
/// so such a name's prefix cannot be exact anyway.
///
/// Deferring the verification is what the flag is for:
/// crafting's stew scan probes every grid name through
/// [`bedrock_stew_effect`], and a prefixed non-flower
/// (`minecraft:cooked_beef`, `minecraft:iron_ingot`, ...)
/// used to pay `strip_prefix`'s 10-byte compare before
/// the dispatch refused its short name -- at
/// [`canonical_stew_flower`] / [`stew_flower_aux`] too,
/// which verified immediately through the test-only
/// `bedrock_short` parse below even though neither
/// needs the short name before its dispatch answers.
/// Now the dispatch runs on the candidate suffix first
/// and the prefix is compared only when a holder/aux
/// actually matched -- the one case where a foreign
/// namespace (`minecrafx:poppy`) could otherwise mint
/// an effect or aux. A holder pays the same compares
/// as before, reordered; a non-holder pays none of the
/// prefix. Semantics-
/// identical for every input at every entry point,
/// pinned by
/// `deferred_prefix_verification_keeps_bedrock_boundary`,
/// `bedrock_short_length_gate_keeps_boundary_semantics`,
/// `parse_gate_and_row_identity_skip_dead_dispatch` and
/// `exact_length_gate_refuses_only_dead_lengths`, which
/// derive the accepted length set (and the 15/16
/// first-byte partition) from the table and folds so a
/// row outside it fails there instead of being gated
/// out silently. The partition reads the first byte by
/// direct index, not `first()`: the 15/16 length arm has
/// already proved the name non-empty, so the `Option`
/// construction and compare `first() == Some(&b'm')`
/// paid on every 15/16-byte probe (the bare
/// `open_eyeblossom` / `golden_dandelion` lengths and
/// the prefixed `poppy` / `tulip` / `allium` lengths)
/// bought nothing the length match had not settled.
/// Pinned by
/// `candidate_first_byte_partition_and_prefix_check_keep_boundary`.
#[inline]
fn bedrock_candidate(item: &str) -> Option<(&str, bool)> {
    match item.len() {
        5 | 6 | 9..=13 | 17 | 18 => Some((item, false)),
        15 | 16 if item.as_bytes()[0] == b'm' => {
            item.get(10..).map(|short| (short, true))
        }
        15 | 16 => Some((item, false)),
        19..=23 | 25..=28 => {
            item.get(10..).map(|short| (short, true))
        }
        _ => None,
    }
}

/// The deferred prefix verification, single definition:
/// `Some(())` when the candidate was bare (nothing to
/// verify) or carries the exact `minecraft:` prefix,
/// `None` for a foreign/doubled namespace. Called only
/// after a holder/aux dispatch matched the candidate
/// suffix, so a non-holder never pays the compare. A
/// boolean `starts_with`, not `strip_prefix`: the
/// remainder slice `strip_prefix` constructs was
/// discarded on every accepted prefixed flower, and
/// nothing here needs it -- the dispatch already
/// matched the suffix `bedrock_candidate` sliced.
/// Pinned by
/// `candidate_first_byte_partition_and_prefix_check_keep_boundary`.
#[inline]
fn verify_prefix(item: &str, unverified: bool) -> Option<()> {
    if unverified && !item.starts_with("minecraft:") {
        return None;
    }
    Some(())
}

/// [`bedrock_candidate`] with the prefix verified
/// immediately. Test-only reference definition: the
/// length-gate tests pin the candidate forms against
/// this immediate parse, while production defers the
/// compare to the holder/aux hit (`verify_prefix`).
#[cfg(test)]
fn bedrock_short(item: &str) -> Option<&str> {
    let (short, unverified) = bedrock_candidate(item)?;
    verify_prefix(item, unverified)?;
    Some(short)
}

/// The Bedrock holder set: [`holder_dispatch`] minus
/// [`STEW_POST_12150_FLOWER`], refused at the short
/// name's first byte, before the dispatch. That flower
/// is the only holder or fold whose short name starts
/// with `g` (derived from the table and folds by
/// `bedrock_holder_refuses_post_12150_at_first_byte`),
/// so every `g`-starting candidate is already `None`
/// in this set -- golden_dandelion by the post-1.21.50
/// exclusion, any other `g` name by matching no holder
/// -- and answering it here is semantics-identical.
/// The old form dispatched first and then filtered the
/// returned row by pointer identity against row 16:
/// that compare, and the `Option::filter` logic around
/// it, ran on every Bedrock probe, hit or miss, when
/// the dispatch was not inlined into the caller and the
/// compiler could not fold it per arm, and
/// golden_dandelion itself paid the whole dispatch
/// only to be filtered out. Now a `g` candidate pays
/// one byte compare and no dispatch, and every other
/// probe pays that same compare -- on the byte the
/// dispatch keys on first anyway -- instead of the
/// post-dispatch pointer compare and filter logic.
/// Callers pass a `bedrock_candidate` short name (at
/// least 5 bytes), so the direct first-byte index and
/// the unguarded dispatch's byte indexes are safe.
#[inline]
fn bedrock_holder(
    short: &str,
) -> Option<&'static (&'static str, &'static str, i32)> {
    if short.as_bytes()[0] == b'g' {
        return None;
    }
    holder_dispatch(short)
}

/// The Bedrock holder row for a whole item name, bare or
/// prefixed: [`bedrock_candidate`] plus [`bedrock_holder`],
/// with the `minecraft:` prefix verified only after the
/// candidate short name matched a holder (see
/// `bedrock_candidate` for why the scan path defers it).
/// A candidate that matched nothing answers `None`
/// whatever its prefix was, and a matched candidate with
/// a foreign prefix answers `None` at the verification,
/// so the accepted set is exactly the one the immediate
/// `bedrock_short` parse accepted.
#[inline]
fn bedrock_holder_item(
    item: &str,
) -> Option<&'static (&'static str, &'static str, i32)> {
    let (short, unverified) = bedrock_candidate(item)?;
    let row = bedrock_holder(short)?;
    verify_prefix(item, unverified)?;
    Some(row)
}

/// Canonical stored id of a stew flower at the Bedrock 1.21.50
/// boundary: [`canonical_stew_flower`] minus
/// [`STEW_POST_12150_FLOWER`], accepting the two forms Bedrock
/// callers pass (bare recipe/grid short name or exact
/// `minecraft:` id; generic `tulip` folds to red and legacy
/// Bedrock `yellow_flower` to dandelion either way). A
/// foreign or doubled namespace (`foo:poppy`,
/// `minecraft:minecraft:poppy`) is `None`, matching
/// [`stew_flower_aux`]'s exact-identity rule — stripping any
/// namespace and re-qualifying would mint a vanilla effect for an
/// item that is not the vanilla flower.
#[inline]
pub fn bedrock_stew_flower(item: &str) -> Option<&'static str> {
    bedrock_holder_item(item).map(|&(flower, _, _)| flower)
}

/// Effect a Bedrock 1.21.50 stew flower carries, as (effect id,
/// ticks): the [`bedrock_stew_flower`] set resolved through
/// [`FLOWER_STEW_EFFECTS`], duration
/// verbatim -- no Bedrock-duration override. The boundary this
/// file owns is naming (bare/prefixed forms, the tulip and
/// `yellow_flower` folds, foreign-namespace refusal), the
/// post-1.21.50 exclusion and the aux carrier below; the ticks
/// are Horizon's, exactly as the production callers pin them
/// (`src/crafting.rs::suspicious_stew_effect` and
/// `src/items.rs::suspicious_stew_effect` both document and
/// test saturation 7t / blindness 220t over this boundary).
/// A partial override that rewrote only blindness and
/// saturation broke that contract and misstated Bedrock
/// besides (its blindness is not the rewritten value either,
/// and it is not the only edition-differing duration), so
/// crafting, mooshroom feeding and eating share this one
/// definition instead of each restating the tulip fold and
/// the post-1.21.50 exclusion (the eating path previously
/// resolved `golden_dandelion` and any foreign namespace,
/// which crafting and feeding refused).
#[inline]
pub fn bedrock_stew_effect(item: &str) -> Option<(&'static str, i32)> {
    // One holder lookup, not two: resolving through
    // `bedrock_stew_flower` and then `stew_effect` scanned
    // `FLOWER_STEW_EFFECTS` twice for the same row. This is
    // that composition inlined -- same `bedrock_candidate`
    // parse (prefix verified on the holder hit, in
    // `bedrock_holder_item`), same folds (arms of the one
    // `holder_dispatch` dispatch, no fold match in front
    // of it), same post-1.21.50 exclusion
    // (`bedrock_holder`, at the first byte) -- so the
    // accepted set and returned ticks are unchanged.
    let &(_, effect, ticks) = bedrock_holder_item(item)?;
    Some((effect, ticks))
}

/// Bedrock suspicious-stew aux carrier, short flower names in aux
/// order: the stack's data/aux is the effect identity, not NBT (BDS
/// 1.21.50 recipe results `suspicious_stew_from_*.json`, including
/// the version overlays that are part of the effective 1.21.50 set:
/// poppy 0, cornflower 1, every tulip 2, azure_bluet 3,
/// lily_of_the_valley 4, dandelion 5, blue_orchid 6, allium 7,
/// oxeye_daisy 8, wither_rose 9, torchflower 10
/// (`vanilla_1.20.0`), open_eyeblossom 11 and closed_eyeblossom 12
/// (`vanilla_1.21.50`); shipwreck/desert-well loot rolls
/// `random_aux_value` 0..=6 and the brown-mooshroom mark variant
/// is the same number). Aux 2 is the generic tulip — all four
/// colours share it. Only golden_dandelion carries a Horizon stew
/// effect with no Bedrock 1.21.50 aux (post-version), so it never
/// appears here. Values are the BDS table verbatim; the former
/// `src/items.rs` copy is deleted in favour of this one.
/// A `static`, not a `const`, for the same reason as
/// `FLOWER_STEW_EFFECTS_ROWS`: [`stew_aux_flower`] indexes it
/// on every creative-variant probe, and a const array may be
/// materialised afresh at that use site instead of read from
/// one read-only table.
static STEW_AUX_FLOWERS: [&str; 13] = [
    "poppy",
    "cornflower",
    "tulip",
    "azure_bluet",
    "lily_of_the_valley",
    "dandelion",
    "blue_orchid",
    "allium",
    "oxeye_daisy",
    "wither_rose",
    "torchflower",
    "open_eyeblossom",
    "closed_eyeblossom",
];

/// Short flower name a stew aux carries, or `None` past aux 12 (not a
/// real stew form; never clamp or guess an effect).
#[inline]
pub fn stew_aux_flower(aux: u32) -> Option<&'static str> {
    STEW_AUX_FLOWERS.get(aux as usize).copied()
}

/// True for the tulip colours sharing the generic Bedrock
/// `tulip` aux entry, derived from [`FLOWER_STEW_EFFECTS`]
/// (its `_tulip` holders) instead of a hand-listed copy of
/// those rows that could drift from the holder table.
/// Test-only: production [`stew_flower_aux`] lists the
/// four colours as dispatch arms instead of paying this
/// helper's holder scan; the tests derive the
/// colour set through here and pin every colour to the
/// generic aux, so the two can never silently desync.
#[cfg(test)]
fn is_tulip_colour(short: &str) -> bool {
    short.ends_with("_tulip") && holder(short).is_some()
}

/// Aux a flower's stew must carry on the stack (crafting output meta
/// / mooshroom mark / creative entry). Bare names and the
/// `minecraft:`-prefixed form both resolve (the two forms the
/// Bedrock-boundary callers pass: recipe-input shorts and grid stack
/// ids), generic `tulip` and legacy Bedrock `yellow_flower`
/// folding to the red-tulip / dandelion aux exactly as
/// [`canonical_stew_flower`] folds them at the name boundaries;
/// a foreign or doubled namespace (`foo:poppy`,
/// `minecraft:minecraft:poppy`) is `None`, matching `stew_effect`'s
/// exact-identity rule — it must not mint a Bedrock aux for an item
/// that is not the vanilla flower. Every tulip colour is aux 2;
/// flowers with no Bedrock 1.21.50 aux (golden_dandelion,
/// non-flowers) are `None` — their stew cannot be represented on a
/// Bedrock stack by aux alone.
#[inline]
pub fn stew_flower_aux(flower: &str) -> Option<u32> {
    // First-byte dispatch, then the whole short name
    // inside that byte's group -- the same shape as
    // `holder_dispatch`, which this aux dispatch had not
    // followed: as one flat name match it compiled to a
    // length jump table with same-length candidates
    // compared in sequence, and its 11-byte group alone
    // has six arms (`azure_bluet`, `white_tulip`,
    // `blue_orchid`, `oxeye_daisy`, `wither_rose`,
    // `torchflower`), so a non-holder of that length paid
    // up to six full-width compares before answering
    // `None`, and the last arm in the group paid five
    // failed compares before its own. First-byte groups
    // hold at most three names, and inside a group the
    // inner match's length dispatch separates every arm
    // except `white_tulip`/`wither_rose` -- the one pair
    // sharing both the first byte and the length (11), so
    // that pair alone still paid two candidate compares
    // (`wither_rose` after a failed `white_tulip` compare,
    // and an 11-byte `w` non-holder like `wheat_seeds`
    // both). The `w` group therefore keys on the second
    // byte too (`h`/`i`), as `holder_dispatch` does,
    // separating the pair before any candidate compare:
    // every probe now reaches at most one candidate
    // compare, and a name whose first byte starts no aux
    // arm -- `golden_dandelion`'s `g` included -- answers
    // `None` at the byte dispatch without any. The
    // dispatch bytes are only keys, never acceptance: the
    // inner match still compares the whole name, so a
    // same-byte, same-length near-miss is `None` exactly
    // as before, pinned by
    // `aux_first_byte_dispatch_never_accepts_on_the_byte_alone`
    // and `w_group_second_byte_dispatch_never_accepts_on_bytes_alone`.
    // The two Bedrock folds are arms of their own
    // (`tulip` sharing the tulip-colour aux,
    // `yellow_flower` the dandelion aux) instead of a
    // `canonical_short` string match in front of this one
    // -- every crafting / mooshroom-bowl probe paid both
    // dispatches for the same name. This likewise replaces
    // the older two sequential lookups for the same name
    // -- a `holder` match to verify acceptance, then a
    // linear `position` scan over all 13
    // `STEW_AUX_FLOWERS` rows (a string compare per row
    // visited, all 13 for a non-holder). Acceptance is
    // unchanged:
    // exactly the Bedrock-representable holder set
    // [`bedrock_stew_flower`] accepts -- every holder
    // except post-1.21.50 `golden_dandelion`, which has no
    // arm and answers `None` like any non-holder, even if
    // `STEW_AUX_FLOWERS` ever gains a row that is not a
    // holder. The four tulip colours share the generic
    // tulip aux directly instead of via a `_tulip`-suffix
    // carrier rewrite, so a `_tulip`-suffixed non-holder
    // (`stone_tulip`) mints nothing.
    // `stew_flower_aux_dispatch_matches_aux_table_exactly`
    // derives its expectations from `STEW_AUX_FLOWERS` and
    // [`FLOWER_STEW_EFFECTS`], so an aux row added,
    // reordered or swapped without its arm fails that
    // test instead of silently desyncing. The prefix is
    // verified only after an aux arm matched, as at the
    // other entry points: a prefixed non-flower used to
    // pay `bedrock_short`'s 10-byte compare before this
    // dispatch refused its short name. The dispatch bytes
    // are read by direct index, not `first()?` / `get(1)`:
    // `bedrock_candidate` only ever returns a short name
    // of at least 5 bytes (bare lengths 5, 6, 9..=13 and
    // 15..=18, or the suffix of a 15/16/19..=23/25..=28-byte
    // prefixed form), so both bytes exist on every path
    // reaching the dispatch and the `Option` construction
    // and compare bought nothing; empty and truncated
    // names are already refused at the candidate parse,
    // before any index. `holder_dispatch` reads its
    // dispatch bytes the same way behind the same
    // candidate parse; only its test-only guarded form
    // (`holder_canonical`) keeps a length guard, for
    // the empty/truncated names tests call it with, so
    // neither dispatch can panic on any entry-point
    // input. Pinned by
    // `aux_dispatch_direct_byte_index_keeps_boundary`.
    let (short, unverified) = bedrock_candidate(flower)?;
    let aux = match short.as_bytes()[0] {
        b'a' => match short {
            "allium" => 7,
            "azure_bluet" => 3,
            _ => return None,
        },
        b'b' => match short {
            "blue_orchid" => 6,
            _ => return None,
        },
        b'c' => match short {
            "cornflower" => 1,
            "closed_eyeblossom" => 12,
            _ => return None,
        },
        b'd' => match short {
            "dandelion" => 5,
            _ => return None,
        },
        b'l' => match short {
            "lily_of_the_valley" => 4,
            _ => return None,
        },
        b'o' => match short {
            "orange_tulip" => 2,
            "oxeye_daisy" => 8,
            "open_eyeblossom" => 11,
            _ => return None,
        },
        b'p' => match short {
            "poppy" => 0,
            "pink_tulip" => 2,
            _ => return None,
        },
        b'r' => match short {
            "red_tulip" => 2,
            _ => return None,
        },
        b't' => match short {
            "tulip" => 2,
            "torchflower" => 10,
            _ => return None,
        },
        b'w' => match short.as_bytes()[1] {
            b'h' => match short {
                "white_tulip" => 2,
                _ => return None,
            },
            b'i' => match short {
                "wither_rose" => 9,
                _ => return None,
            },
            _ => return None,
        },
        b'y' => match short {
            "yellow_flower" => 5,
            _ => return None,
        },
        _ => return None,
    };
    verify_prefix(flower, unverified)?;
    Some(aux)
}

/// The aux carrier's effects in aux order, one entry per
/// [`STEW_AUX_FLOWERS`] row. Each entry is read out of
/// [`FLOWER_STEW_EFFECTS`] by holder-row index at compile
/// time -- the aux table's flowers located in the holder
/// table (aux order is not table order; post-1.21.50
/// `golden_dandelion`, row 16, has no aux and no entry;
/// aux 2's generic tulip reads the red-tulip row) -- so
/// no effect id or tick count is hand-copied here to
/// drift from the holder table. Only the row *order* is
/// restated, and `aux_dispatches_agree_with_name_boundaries`
/// plus `aux_effect_table_is_the_indexed_holder_rows`
/// derive every entry's expectation from
/// `STEW_AUX_FLOWERS` through the name path, so an aux
/// row added, reordered or swapped without its entry
/// fails there instead of silently desyncing. A `static`
/// for the same reason as `STEW_AUX_FLOWERS`:
/// [`stew_aux_effect`] indexes it on the stew-eating
/// path, and a const array may be materialised afresh at
/// that use site instead of read from one read-only
/// table.
static STEW_AUX_EFFECTS: [(&str, i32); 13] = [
    (FLOWER_STEW_EFFECTS[1].1, FLOWER_STEW_EFFECTS[1].2), // poppy
    (FLOWER_STEW_EFFECTS[10].1, FLOWER_STEW_EFFECTS[10].2), // cornflower
    (FLOWER_STEW_EFFECTS[5].1, FLOWER_STEW_EFFECTS[5].2), // tulip -> red_tulip
    (FLOWER_STEW_EFFECTS[4].1, FLOWER_STEW_EFFECTS[4].2), // azure_bluet
    (FLOWER_STEW_EFFECTS[12].1, FLOWER_STEW_EFFECTS[12].2), // lily_of_the_valley
    (FLOWER_STEW_EFFECTS[0].1, FLOWER_STEW_EFFECTS[0].2), // dandelion
    (FLOWER_STEW_EFFECTS[2].1, FLOWER_STEW_EFFECTS[2].2), // blue_orchid
    (FLOWER_STEW_EFFECTS[3].1, FLOWER_STEW_EFFECTS[3].2), // allium
    (FLOWER_STEW_EFFECTS[9].1, FLOWER_STEW_EFFECTS[9].2), // oxeye_daisy
    (FLOWER_STEW_EFFECTS[11].1, FLOWER_STEW_EFFECTS[11].2), // wither_rose
    (FLOWER_STEW_EFFECTS[13].1, FLOWER_STEW_EFFECTS[13].2), // torchflower
    (FLOWER_STEW_EFFECTS[14].1, FLOWER_STEW_EFFECTS[14].2), // open_eyeblossom
    (FLOWER_STEW_EFFECTS[15].1, FLOWER_STEW_EFFECTS[15].2), // closed_eyeblossom
];

/// Effect a stew aux carries, as (effect id, ticks) through the
/// same [`FLOWER_STEW_EFFECTS`] entries as the flower path,
/// duration verbatim exactly as [`bedrock_stew_effect`] returns
/// it (the aux carrier selects the flower; it does not rewrite
/// Horizon's ticks): aux 2's generic tulip resolves to the
/// red-tulip entry, every other aux flower to its own entry.
/// `None` past aux 12.
#[inline]
pub fn stew_aux_effect(aux: u32) -> Option<(&'static str, i32)> {
    // One bounds-checked indexed load, exactly as
    // `stew_aux_flower` reads its carrier table. This
    // replaces a 13-arm match on the aux number returning
    // a holder-row reference, through which the effect
    // and ticks were then loaded on the stew-eating path
    // -- the input was already the exact integer identity,
    // so neither a branch dispatch nor a row indirection
    // was needed to reach two values that sit in aux
    // order in `STEW_AUX_EFFECTS`.
    STEW_AUX_EFFECTS.get(aux as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_flower_maps_to_its_blocks_stew_effect() {
        // Read off `Blocks`'s constructor sites, in constructor
        // order: the classic flowers (12 `FlowerBlock` sites plus
        // `WitherRoseBlock`), then torchflower (1.20), the two
        // eyeblossoms' `EyeblossomBlock.Type` values (1.21.4) and
        // golden_dandelion (26.1) last. Torchflower/golden were
        // previously inserted before poppy, so the stew recipe
        // rows crafting derives from this table registered out
        // of vanilla order.
        let expected = [
            ("minecraft:dandelion", "minecraft:saturation", 7),
            ("minecraft:poppy", "minecraft:night_vision", 100),
            ("minecraft:blue_orchid", "minecraft:saturation", 7),
            ("minecraft:allium", "minecraft:fire_resistance", 60),
            ("minecraft:azure_bluet", "minecraft:blindness", 220),
            ("minecraft:red_tulip", "minecraft:weakness", 140),
            ("minecraft:orange_tulip", "minecraft:weakness", 140),
            ("minecraft:white_tulip", "minecraft:weakness", 140),
            ("minecraft:pink_tulip", "minecraft:weakness", 140),
            ("minecraft:oxeye_daisy", "minecraft:regeneration", 140),
            ("minecraft:cornflower", "minecraft:jump_boost", 100),
            ("minecraft:wither_rose", "minecraft:wither", 140),
            ("minecraft:lily_of_the_valley", "minecraft:poison", 220),
            ("minecraft:torchflower", "minecraft:night_vision", 100),
            ("minecraft:open_eyeblossom", "minecraft:blindness", 220),
            ("minecraft:closed_eyeblossom", "minecraft:nausea", 140),
            ("minecraft:golden_dandelion", "minecraft:saturation", 7),
        ];
        assert_eq!(FLOWER_STEW_EFFECTS, expected);
        assert_eq!(FLOWER_STEW_EFFECTS.len(), 17);
        for (flower, effect, ticks) in expected {
            assert_eq!(stew_effect(flower), Some((effect, ticks)), "{flower}");
        }
        let mut seen = std::collections::HashSet::new();
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            assert!(seen.insert(flower), "duplicate flower {flower}");
        }
        assert_eq!(stew_effect("minecraft:mushroom_stew"), None);
    }

    #[test]
    fn lookup_is_exact_and_entries_satisfy_caller_contract() {
        // Callers canonicalise before calling and strip `minecraft:` from
        // the effect id afterwards, so bare/generic/near-miss names must
        // stay None and every stored id must be namespaced, ticks > 0.
        for name in [
            "poppy",
            "minecraft:tulip",
            "minecraft:sunflower",
            "minecraft:lilac",
            "minecraft:rose_bush",
            "minecraft:peony",
            "minecraft:pink_petals",
            "minecraft:flowering_azalea",
            "minecraft:poppy ",
            "Minecraft:poppy",
            "",
        ] {
            assert_eq!(stew_effect(name), None, "{name:?}");
        }
        for (flower, effect, ticks) in FLOWER_STEW_EFFECTS {
            assert!(flower.starts_with("minecraft:"), "{flower}");
            assert!(effect.starts_with("minecraft:"), "{effect}");
            assert!(ticks > 0, "{flower} ticks {ticks}");
        }
    }

    #[test]
    fn canonical_flower_derives_the_mooshroom_set() {
        // Every holder canonicalises to itself and carries an effect;
        // generic Bedrock tulip folds to red (legacy yellow_flower
        // to dandelion, pinned below).
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            assert_eq!(canonical_stew_flower(flower), Some(flower));
            assert!(stew_effect(canonical_stew_flower(flower).unwrap()).is_some());
        }
        assert_eq!(
            canonical_stew_flower("minecraft:tulip"),
            Some("minecraft:red_tulip")
        );
        for name in [
            "sunflower",
            "minecraft:sunflower",
            "minecraft:pink_petals",
            "minecraft:flowering_azalea",
            "minecraft:stone",
            "",
        ] {
            assert_eq!(canonical_stew_flower(name), None, "{name:?}");
        }
        // The set `src/mob_passive.rs::mooshroom_stew_flower` accepts
        // is exactly this derivation minus post-1.21.50
        // golden_dandelion: 16 stored ids, in table order.
        let stored: Vec<_> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| canonical_stew_flower(flower).unwrap())
            .filter(|flower| *flower != STEW_POST_12150_FLOWER)
            .collect();
        assert_eq!(
            stored,
            [
                "minecraft:dandelion",
                "minecraft:poppy",
                "minecraft:blue_orchid",
                "minecraft:allium",
                "minecraft:azure_bluet",
                "minecraft:red_tulip",
                "minecraft:orange_tulip",
                "minecraft:white_tulip",
                "minecraft:pink_tulip",
                "minecraft:oxeye_daisy",
                "minecraft:cornflower",
                "minecraft:wither_rose",
                "minecraft:lily_of_the_valley",
                "minecraft:torchflower",
                "minecraft:open_eyeblossom",
                "minecraft:closed_eyeblossom",
            ]
        );
    }

    #[test]
    fn bedrock_boundary_is_the_one_craft_feed_eat_definition() {
        // Every holder except post-1.21.50 golden_dandelion
        // resolves at the Bedrock boundary, bare or prefixed,
        // with the Horizon effect verbatim; generic tulip folds
        // to red in both forms.
        for (flower, effect, ticks) in FLOWER_STEW_EFFECTS {
            let short = flower.strip_prefix("minecraft:").unwrap();
            if flower == STEW_POST_12150_FLOWER {
                assert_eq!(bedrock_stew_flower(flower), None);
                assert_eq!(bedrock_stew_flower(short), None);
                assert_eq!(bedrock_stew_effect(flower), None);
                assert_eq!(bedrock_stew_effect(short), None);
                // Still a Horizon holder on the exact path.
                assert_eq!(stew_effect(flower), Some((effect, ticks)));
                continue;
            }
            assert_eq!(bedrock_stew_flower(flower), Some(flower));
            assert_eq!(bedrock_stew_flower(short), Some(flower));
            // Durations are the Horizon ticks verbatim: no
            // Bedrock-duration override at this boundary.
            let bedrock = (effect, ticks);
            assert_eq!(bedrock_stew_effect(flower), Some(bedrock));
            assert_eq!(bedrock_stew_effect(short), Some(bedrock));
        }
        // The craftable/feedable/eatable set crafting's
        // `stew_craft_flowers` derives from this boundary:
        // exactly 16 of the 17 Horizon holders.
        assert_eq!(
            FLOWER_STEW_EFFECTS
                .iter()
                .filter(|(flower, _, _)| {
                    bedrock_stew_flower(flower).is_some()
                })
                .count(),
            16
        );
        // The boundary is canonical minus post-1.21.50
        // (the same `holder_canonical` dispatch, through
        // `bedrock_holder`), never a restated copy: prefixed
        // forms agree
        // with `canonical_stew_flower` filtered, bare forms
        // with the same value.
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            let short = flower.strip_prefix("minecraft:").unwrap();
            let expected = canonical_stew_flower(flower)
                .filter(|f| *f != STEW_POST_12150_FLOWER);
            assert_eq!(bedrock_stew_flower(flower), expected, "{flower}");
            assert_eq!(bedrock_stew_flower(short), expected, "{short}");
        }
        assert_eq!(
            bedrock_stew_flower("tulip"),
            canonical_stew_flower("minecraft:tulip")
        );
        assert_eq!(
            bedrock_stew_flower("tulip"),
            Some("minecraft:red_tulip")
        );
        assert_eq!(
            bedrock_stew_flower("minecraft:tulip"),
            Some("minecraft:red_tulip")
        );
        assert_eq!(
            bedrock_stew_effect("tulip"),
            stew_effect("minecraft:red_tulip")
        );
        // Foreign/doubled namespaces and non-holders never mint
        // a Bedrock flower or effect.
        for name in [
            "foo:poppy",
            "minecraft:minecraft:poppy",
            ":poppy",
            "minecraft:",
            "minecraft:sunflower",
            "sunflower",
            "minecraft:stone",
            "",
        ] {
            assert_eq!(bedrock_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_effect(name), None, "{name:?}");
        }
    }

    #[test]
    fn stew_aux_carrier_round_trips_bds_table() {
        // BDS 1.21.50 recipe-result data values, aux order, with
        // the Horizon effect each aux must resolve to, duration
        // verbatim (blindness 220t / saturation 7t, as the
        // crafting/eating callers pin over this boundary).
        let expected = [
            ("poppy", "minecraft:night_vision", 100),
            ("cornflower", "minecraft:jump_boost", 100),
            ("tulip", "minecraft:weakness", 140),
            ("azure_bluet", "minecraft:blindness", 220),
            ("lily_of_the_valley", "minecraft:poison", 220),
            ("dandelion", "minecraft:saturation", 7),
            ("blue_orchid", "minecraft:saturation", 7),
            ("allium", "minecraft:fire_resistance", 60),
            ("oxeye_daisy", "minecraft:regeneration", 140),
            ("wither_rose", "minecraft:wither", 140),
            ("torchflower", "minecraft:night_vision", 100),
            ("open_eyeblossom", "minecraft:blindness", 220),
            ("closed_eyeblossom", "minecraft:nausea", 140),
        ];
        assert_eq!(STEW_AUX_FLOWERS.len(), expected.len());
        for (aux, (flower, effect, ticks)) in expected.iter().enumerate() {
            let aux = aux as u32;
            assert_eq!(STEW_AUX_FLOWERS[aux as usize], *flower);
            assert_eq!(stew_aux_flower(aux), Some(*flower), "aux {aux}");
            assert_eq!(stew_aux_effect(aux), Some((*effect, *ticks)), "aux {aux}");
            // The aux effect is the Bedrock flower path's effect,
            // not a copy: generic tulip via red, the rest via
            // their own entry.
            let canonical = if *flower == "tulip" {
                "minecraft:red_tulip".to_string()
            } else {
                format!("minecraft:{flower}")
            };
            assert_eq!(
                stew_aux_effect(aux),
                bedrock_stew_effect(&canonical),
                "aux {aux}"
            );
            assert_eq!(stew_flower_aux(flower), Some(aux), "{flower}");
            assert_eq!(
                stew_flower_aux(&format!("minecraft:{flower}")),
                Some(aux),
                "{flower}"
            );
        }
        // All four tulip colours share aux 2, bare or prefixed,
        // derived from the generic `tulip` entry's position in
        // the aux table (never a hard-coded number).
        let tulip_aux = STEW_AUX_FLOWERS
            .iter()
            .position(|f| *f == "tulip")
            .map(|i| i as u32);
        assert_eq!(tulip_aux, Some(2));
        // The colours are derived from the holder table, not
        // hand-listed: exactly its four `_tulip` rows.
        let tulip_colours: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .filter(|short| is_tulip_colour(short))
            .collect();
        assert_eq!(
            tulip_colours,
            ["red_tulip", "orange_tulip", "white_tulip", "pink_tulip"]
        );
        assert!(!is_tulip_colour("tulip"));
        assert!(!is_tulip_colour("stone_tulip"));
        for tulip in tulip_colours {
            assert_eq!(stew_flower_aux(tulip), tulip_aux, "{tulip}");
            assert_eq!(
                stew_flower_aux(&format!("minecraft:{tulip}")),
                tulip_aux
            );
            // Colours keep their own canonical id (only the
            // generic Bedrock `tulip` folds to red).
            assert_eq!(
                canonical_stew_flower(&format!("minecraft:{tulip}")),
                Some(match tulip {
                    "red_tulip" => "minecraft:red_tulip",
                    "orange_tulip" => "minecraft:orange_tulip",
                    "pink_tulip" => "minecraft:pink_tulip",
                    _ => "minecraft:white_tulip",
                })
            );
        }
        // Past aux 12: no form, no guessed effect.
        assert_eq!(stew_aux_flower(13), None);
        assert_eq!(stew_aux_effect(13), None);
        assert_eq!(stew_aux_flower(u32::MAX), None);
        assert_eq!(stew_aux_effect(u32::MAX), None);
        // Post-1.21.50 / non-effect flowers have no Bedrock aux.
        for flower in [
            "golden_dandelion",
            "sunflower",
            "pink_petals",
            "stone",
            "",
        ] {
            assert_eq!(stew_flower_aux(flower), None, "{flower}");
            assert_eq!(stew_flower_aux(&format!("minecraft:{flower}")), None);
        }
        // Foreign/doubled namespaces never mint an aux, even when
        // the short name is a real stew flower.
        for flower in [
            "foo:poppy",
            "minecraft:minecraft:poppy",
            ":poppy",
            "foo:red_tulip",
            "POPPY",
            "minecraft:POPPY",
            "minecraft:",
        ] {
            assert_eq!(stew_flower_aux(flower), None, "{flower}");
        }
    }

    #[test]
    fn tulip_fold_agrees_across_every_entry_point() {
        // The generic Bedrock `tulip` fold (`canonical_short`
        // at the name boundaries, a dispatch arm in the aux
        // carrier): mooshroom canonicalisation, the
        // craft/feed/eat boundary and the aux carrier must
        // all land on the red-tulip holder and its effect,
        // never restated folds drifting apart.
        assert_eq!(
            canonical_stew_flower("minecraft:tulip"),
            bedrock_stew_flower("minecraft:tulip")
        );
        assert_eq!(
            bedrock_stew_flower("tulip"),
            Some("minecraft:red_tulip")
        );
        assert_eq!(
            bedrock_stew_effect("tulip"),
            stew_effect("minecraft:red_tulip")
        );
        let tulip_aux = stew_flower_aux("tulip").unwrap();
        assert_eq!(stew_aux_flower(tulip_aux), Some("tulip"));
        assert_eq!(
            stew_aux_effect(tulip_aux),
            bedrock_stew_effect("tulip")
        );
        // Each colour keeps its own canonical id but shares
        // the generic aux and the red entry's effect values.
        for (flower, effect, ticks) in FLOWER_STEW_EFFECTS {
            let short = flower.strip_prefix("minecraft:").unwrap();
            if is_tulip_colour(short) {
                assert_eq!(canonical_stew_flower(flower), Some(flower));
                assert_eq!(bedrock_stew_flower(flower), Some(flower));
                assert_eq!(stew_flower_aux(flower), Some(tulip_aux));
                assert_eq!(
                    stew_aux_effect(tulip_aux),
                    Some((effect, ticks)),
                    "{flower}"
                );
            }
        }
    }

    #[test]
    fn aux_carrier_covers_exactly_the_bedrock_representable_holders() {
        // Completeness both ways, so the Bedrock aux table can
        // never silently drift from the Horizon holder table:
        // every holder except post-1.21.50 golden_dandelion has
        // an aux (the four tulips sharing aux 2), and every aux
        // resolves back to a holder carrying that aux's effect.
        for (flower, effect, ticks) in FLOWER_STEW_EFFECTS {
            let aux = stew_flower_aux(flower);
            if flower == STEW_POST_12150_FLOWER {
                assert_eq!(aux, None, "{flower}");
            } else {
                let aux = aux.unwrap_or_else(|| {
                    panic!("{flower} has no Bedrock aux")
                });
                assert_eq!(
                    stew_aux_effect(aux),
                    Some((effect, ticks)),
                    "{flower} aux {aux}"
                );
            }
        }
        // No duplicate aux row: a repeated name would make
        // the later aux unreachable from `stew_flower_aux`
        // (it returns the first position) while
        // `stew_aux_flower` still minted it, silently
        // splitting the carrier in two.
        let mut seen_aux = std::collections::HashSet::new();
        for flower in STEW_AUX_FLOWERS {
            assert!(seen_aux.insert(flower), "duplicate aux {flower}");
        }
        for aux in 0..STEW_AUX_FLOWERS.len() as u32 {
            let short = stew_aux_flower(aux).unwrap();
            let canonical = if short == "tulip" {
                "minecraft:red_tulip".to_string()
            } else {
                format!("minecraft:{short}")
            };
            assert_eq!(
                canonical_stew_flower(&canonical),
                Some(canonical.as_str()),
                "aux {aux} {short}"
            );
            assert_eq!(stew_flower_aux(&canonical), Some(aux));
        }
    }

    #[test]
    fn malformed_names_agree_across_bedrock_entry_points() {
        // One namespace parse (`bedrock_candidate`, verified
        // on the holder/aux hit) backs every
        // Bedrock entry point, so a malformed/foreign name
        // must be refused by flower, effect and aux alike --
        // never an effect without an aux or vice versa.
        for name in [
            "",
            ":",
            ":poppy",
            "minecraft:",
            "foo:poppy",
            "minecraft:minecraft:poppy",
            "minecraft:poppy:extra",
            "poppy:extra",
            " minecraft:poppy",
            "minecraft:poppy ",
            "Minecraft:poppy",
            "POPPY",
        ] {
            assert_eq!(bedrock_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_effect(name), None, "{name:?}");
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
            assert_eq!(canonical_stew_flower(name), None, "{name:?}");
        }
        // Conversely every name one entry point accepts, the
        // others accept too (bare and prefixed forms), and
        // the aux it mints resolves back to its effect.
        for (flower, effect, ticks) in FLOWER_STEW_EFFECTS {
            if flower == STEW_POST_12150_FLOWER {
                continue;
            }
            let short = flower.strip_prefix("minecraft:").unwrap();
            for name in [flower, short] {
                assert_eq!(bedrock_stew_flower(name), Some(flower));
                let bedrock = (effect, ticks);
                assert_eq!(bedrock_stew_effect(name), Some(bedrock));
                let aux = stew_flower_aux(name).unwrap();
                assert_eq!(stew_aux_effect(aux), Some(bedrock));
            }
        }
    }

    #[test]
    fn bedrock_legacy_yellow_flower_is_dandelion_everywhere() {
        // `yellow_flower` is the actual BDS 1.21.50 dandelion
        // id (name-only unambiguous; `blocks::bedrock_java_name`
        // harmonises it to dandelion), so every Bedrock
        // boundary must resolve it exactly as dandelion --
        // canonical store, craft/feed/eat effect and aux --
        // while the exact Horizon path stays identity-only.
        for name in ["yellow_flower", "minecraft:yellow_flower"] {
            assert_eq!(
                bedrock_stew_flower(name),
                Some("minecraft:dandelion"),
                "{name}"
            );
            assert_eq!(
                bedrock_stew_effect(name),
                Some(("minecraft:saturation", 7)),
                "{name}"
            );
            assert_eq!(stew_flower_aux(name), Some(5), "{name}");
            assert_eq!(
                stew_flower_aux(name),
                stew_flower_aux("minecraft:dandelion"),
                "{name}"
            );
        }
        assert_eq!(
            canonical_stew_flower("minecraft:yellow_flower"),
            Some("minecraft:dandelion")
        );
        assert_eq!(stew_effect("minecraft:yellow_flower"), None);
        // `red_flower` is aux-carrying (poppy..lily_of_the_valley
        // by data value), so name-only it must stay refused at
        // every boundary, never guessed as poppy.
        for name in ["red_flower", "minecraft:red_flower"] {
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(stew_flower_aux(name), None, "{name}");
        }
        assert_eq!(canonical_stew_flower("minecraft:red_flower"), None);
        assert_eq!(canonical_stew_flower("red_flower"), None);
    }

    #[test]
    fn canonical_accepts_bare_forms_like_every_other_boundary() {
        // Regression: canonical (mooshroom feeding) was the one
        // boundary refusing bare short names, while craft/eat
        // (`bedrock_stew_flower`/`bedrock_stew_effect`) and the
        // aux carrier accepted them, BDS's mooshroom equipment
        // filters name the flowers bare, and the aux carrier's
        // own names are bare -- so an aux name could not
        // round-trip through canonical at all. Bare and
        // prefixed forms must now agree everywhere, with the
        // Bedrock boundary literally canonical minus
        // post-1.21.50 for both forms.
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            let short = flower.strip_prefix("minecraft:").unwrap();
            assert_eq!(canonical_stew_flower(short), Some(flower), "{short}");
            assert_eq!(
                canonical_stew_flower(short),
                canonical_stew_flower(flower),
                "{short}"
            );
            let expected = canonical_stew_flower(short)
                .filter(|f| *f != STEW_POST_12150_FLOWER);
            assert_eq!(bedrock_stew_flower(short), expected, "{short}");
            assert_eq!(bedrock_stew_flower(flower), expected, "{flower}");
        }
        // The folds agree bare and prefixed at canonical too.
        for name in ["tulip", "minecraft:tulip"] {
            assert_eq!(
                canonical_stew_flower(name),
                Some("minecraft:red_tulip"),
                "{name}"
            );
        }
        for name in ["yellow_flower", "minecraft:yellow_flower"] {
            assert_eq!(
                canonical_stew_flower(name),
                Some("minecraft:dandelion"),
                "{name}"
            );
        }
        // Every aux carrier name round-trips: aux -> bare name
        // -> canonical stored id -> the same aux.
        for aux in 0..STEW_AUX_FLOWERS.len() as u32 {
            let name = stew_aux_flower(aux).unwrap();
            let stored = canonical_stew_flower(name)
                .unwrap_or_else(|| panic!("aux {aux} {name} not canonical"));
            assert_eq!(stew_flower_aux(stored), Some(aux), "aux {aux}");
            assert_eq!(bedrock_stew_flower(name), Some(stored), "aux {aux}");
        }
        // Widening to bare forms must not widen namespaces:
        // foreign/doubled/empty-colon names stay refused.
        for name in [
            "foo:poppy",
            "minecraft:minecraft:poppy",
            ":poppy",
            "poppy:extra",
            "minecraft:",
            "Minecraft:poppy",
            "POPPY",
        ] {
            assert_eq!(canonical_stew_flower(name), None, "{name:?}");
        }
    }

    #[test]
    fn bedrock_boundary_keeps_horizon_durations_verbatim() {
        // Regression: a partial Bedrock-duration override here
        // (blindness 220t -> 140t, saturation 7t -> 6t, every
        // other duration untouched) contradicted the pinned
        // caller contract -- `src/crafting.rs` and
        // `src/items.rs` both document and test "no Bedrock
        // duration override" (saturation 7t, blindness 220t)
        // over this same boundary, so their crafting/eating
        // tests failed against it -- and its premise was
        // wrong: Bedrock blindness is not 140t either, and it
        // is not the only duration that differs by edition.
        // The Bedrock boundary in this file is naming, the
        // post-1.21.50 exclusion and the aux carrier;
        // durations are the Horizon entries verbatim at every
        // entry point, flower and aux alike.
        for (flower, effect, ticks) in FLOWER_STEW_EFFECTS {
            if flower == STEW_POST_12150_FLOWER {
                continue;
            }
            assert_eq!(
                bedrock_stew_effect(flower),
                Some((effect, ticks)),
                "{flower}"
            );
            let aux = stew_flower_aux(flower).unwrap();
            assert_eq!(
                stew_aux_effect(aux),
                Some((effect, ticks)),
                "{flower} aux {aux}"
            );
        }
        // The two values the override used to rewrite.
        assert_eq!(
            bedrock_stew_effect("azure_bluet"),
            Some(("minecraft:blindness", 220))
        );
        assert_eq!(
            bedrock_stew_effect("open_eyeblossom"),
            Some(("minecraft:blindness", 220))
        );
        assert_eq!(
            bedrock_stew_effect("dandelion"),
            Some(("minecraft:saturation", 7))
        );
        assert_eq!(
            bedrock_stew_effect("blue_orchid"),
            Some(("minecraft:saturation", 7))
        );
    }

    #[test]
    fn single_lookup_paths_keep_exact_boundary_semantics() {
        // Regression guard for the one-scan refactor:
        // `bedrock_stew_effect` no longer composes
        // `bedrock_stew_flower` + `stew_effect`, and
        // `stew_flower_aux` dispatches directly instead of
        // re-verifying the holder through `is_tulip_colour`.
        // The inlined forms must
        // keep the exact accepted set: post-1.21.50 golden
        // excluded from the effect path in both name forms
        // (while staying a canonical holder), both Bedrock
        // folds resolving, foreign namespaces refused, and
        // a `_tulip`-suffixed non-holder minting no aux, so
        // `stone_tulip` pins that only the four listed
        // colours share the generic tulip aux.
        for name in ["golden_dandelion", "minecraft:golden_dandelion"] {
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(
                canonical_stew_flower(name),
                Some(STEW_POST_12150_FLOWER),
                "{name}"
            );
        }
        assert_eq!(
            bedrock_stew_effect("yellow_flower"),
            bedrock_stew_effect("minecraft:dandelion")
        );
        assert_eq!(
            bedrock_stew_effect("tulip"),
            bedrock_stew_effect("minecraft:red_tulip")
        );
        for name in ["foo:poppy", "minecraft:minecraft:poppy", "stone"] {
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
        }
        for name in ["stone_tulip", "minecraft:stone_tulip", "_tulip"] {
            assert_eq!(stew_flower_aux(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
        }
        // Every holder's single-lookup effect still equals
        // the composed definition it replaced.
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            assert_eq!(
                bedrock_stew_effect(flower),
                bedrock_stew_flower(flower).and_then(stew_effect),
                "{flower}"
            );
        }
    }

    #[test]
    fn holder_dispatch_matches_table_exactly() {
        // Regression guard for replacing `holder`'s linear
        // scan (a `strip_prefix` per row visited, all 17 rows
        // for a non-holder) with `match` dispatch: the arms
        // are a second listing of the short names, so derive
        // the expectation from the table itself -- every row
        // must dispatch to that exact row (the tuple carries
        // the flower id, so a swapped arm between same-effect
        // rows like the tulips is caught), and a row
        // added/reordered without its arm fails here. (Row
        // identity by pointer is pinned separately by
        // `dispatch_rows_are_the_one_static_table`.)
        for (index, row) in FLOWER_STEW_EFFECTS.iter().enumerate() {
            let short = row.0.strip_prefix("minecraft:").unwrap();
            let found = holder(short)
                .unwrap_or_else(|| panic!("{short} has no holder arm"));
            assert_eq!(
                found, row,
                "{short} dispatched to {found:?}, want row {index}"
            );
            // Near misses the old exact scan refused stay
            // refused: truncated, extended and prefixed
            // forms are not holders.
            assert_eq!(holder(&short[..short.len() - 1]), None, "{short}");
            assert_eq!(holder(&format!("{short}s")), None, "{short}");
            assert_eq!(holder(row.0), None, "{}", row.0);
        }
        // The folds live above `holder` in `canonical_short`;
        // dispatch must not absorb them, or the exact
        // Horizon path (`stew_effect`) would start accepting
        // generic/legacy Bedrock names.
        for name in ["tulip", "yellow_flower", "red_flower", "stone", ""] {
            assert_eq!(holder(name), None, "{name:?}");
        }
        assert_eq!(stew_effect("minecraft:tulip"), None);
        assert_eq!(stew_effect("minecraft:yellow_flower"), None);
    }

    #[test]
    fn stew_flower_aux_dispatch_matches_aux_table_exactly() {
        // Regression guard for replacing `stew_flower_aux`'s
        // holder match + linear `position` scan over
        // `STEW_AUX_FLOWERS` with single `match` dispatch:
        // the arms restate the aux numbers, so derive every
        // expectation from the tables themselves. Each aux
        // row must dispatch back to its own index (a swapped
        // arm between same-effect rows like dandelion /
        // blue_orchid is caught), in bare and prefixed form.
        for (aux, flower) in STEW_AUX_FLOWERS.iter().enumerate() {
            let aux = aux as u32;
            assert_eq!(stew_flower_aux(flower), Some(aux), "{flower}");
            assert_eq!(
                stew_flower_aux(&format!("minecraft:{flower}")),
                Some(aux),
                "{flower}"
            );
            assert_eq!(stew_aux_flower(aux), Some(*flower), "aux {aux}");
        }
        // Every holder except post-1.21.50 golden_dandelion
        // dispatches to an aux whose carrier is that holder
        // (the generic `tulip` carrier for the four colours);
        // golden has no arm and stays `None`.
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            let short = flower.strip_prefix("minecraft:").unwrap();
            if flower == STEW_POST_12150_FLOWER {
                assert_eq!(stew_flower_aux(flower), None, "{flower}");
                assert_eq!(stew_flower_aux(short), None, "{short}");
                continue;
            }
            let aux = stew_flower_aux(flower)
                .unwrap_or_else(|| panic!("{flower} has no aux arm"));
            let carrier = stew_aux_flower(aux).unwrap();
            if is_tulip_colour(short) {
                assert_eq!(carrier, "tulip", "{flower}");
            } else {
                assert_eq!(carrier, short, "{flower}");
            }
        }
        // The folds still resolve through dispatch, and
        // near misses the old holder+scan form refused stay
        // refused: `_tulip`-suffixed non-holders, truncated /
        // extended names and foreign namespaces mint no aux.
        assert_eq!(stew_flower_aux("tulip"), stew_flower_aux("red_tulip"));
        assert_eq!(
            stew_flower_aux("yellow_flower"),
            stew_flower_aux("dandelion")
        );
        for name in [
            "stone_tulip",
            "minecraft:stone_tulip",
            "_tulip",
            "popp",
            "poppys",
            "red_tulips",
            "foo:poppy",
            "minecraft:minecraft:poppy",
            "red_flower",
            "stone",
            "",
        ] {
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
    }

    #[test]
    fn colon_names_refused_without_the_contains_scan() {
        // Regression guard for dropping `bedrock_short`'s
        // `contains(':')` rescan: refusal of empty and
        // colon-carrying names now rests entirely on every
        // downstream dispatch matching exact colon-free
        // literals. Derive the probes from the tables
        // themselves -- every holder and both folds, with a
        // colon spliced at each position class (foreign
        // namespace, doubled namespace, trailing/leading
        // colon, colon inside the short name) -- and pin
        // that no entry point mints a flower, effect or aux
        // for any of them, while the un-spliced forms still
        // resolve exactly as before.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        for short in shorts {
            for name in [
                format!("foo:{short}"),
                format!("minecraft:minecraft:{short}"),
                format!("minecraft:{short}:extra"),
                format!("{short}:extra"),
                format!("{short}:"),
                format!(":{short}"),
                format!("minecraft:{}:{}", &short[..2], &short[2..]),
            ] {
                assert_eq!(
                    canonical_stew_flower(&name),
                    None,
                    "{name:?}"
                );
                assert_eq!(bedrock_stew_flower(&name), None, "{name:?}");
                assert_eq!(bedrock_stew_effect(&name), None, "{name:?}");
                assert_eq!(stew_flower_aux(&name), None, "{name:?}");
            }
            // The bare and prefixed forms the scan used to
            // wave through still resolve (golden_dandelion
            // canonical-only, as at every boundary).
            assert!(canonical_stew_flower(short).is_some(), "{short}");
            assert_eq!(
                canonical_stew_flower(&format!("minecraft:{short}")),
                canonical_stew_flower(short),
                "{short}"
            );
        }
        for name in ["", "minecraft:", ":", "minecraft::"] {
            assert_eq!(canonical_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_effect(name), None, "{name:?}");
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
    }

    #[test]
    fn aux_dispatches_agree_with_name_boundaries() {
        // Regression guard for the aux carrier dispatching
        // on its own keys instead of round-tripping through
        // names: `stew_aux_effect` used to resolve the aux
        // to a flower name and run `canonical_short` +
        // `holder` string matches over it, and
        // `stew_flower_aux` ran `canonical_short` in front
        // of its own dispatch. Both now carry their fold /
        // row selection directly (dispatch arms and the
        // indexed `STEW_AUX_EFFECTS` table), so derive
        // every expectation from the tables through the
        // name path they replaced -- an aux row added,
        // reordered or swapped (or a fold retargeted at
        // the name boundaries) without its arm/entry
        // fails here.
        for (aux, flower) in STEW_AUX_FLOWERS.iter().enumerate() {
            let aux = aux as u32;
            // The name path: aux -> carrier name -> folded
            // holder -> (effect, ticks).
            let expected =
                holder_effect(canonical_short(flower));
            assert!(expected.is_some(), "aux {aux} {flower}");
            assert_eq!(stew_aux_effect(aux), expected, "aux {aux}");
            assert_eq!(
                stew_aux_effect(aux),
                bedrock_stew_effect(flower),
                "aux {aux} {flower}"
            );
        }
        // Past the table the integer dispatch mints nothing,
        // including the values a clamped/wrapped lookup
        // would alias back onto a real aux.
        for aux in [
            STEW_AUX_FLOWERS.len() as u32,
            STEW_AUX_FLOWERS.len() as u32 + 1,
            100,
            u32::MAX - 1,
            u32::MAX,
        ] {
            assert_eq!(stew_aux_effect(aux), None, "aux {aux}");
            assert_eq!(stew_aux_flower(aux), None, "aux {aux}");
        }
        // The fold arms land on exactly the holders
        // `canonical_short` folds to, bare and prefixed,
        // and the aux they mint carries that holder's
        // effect.
        for (fold, holder_name) in
            [("tulip", "red_tulip"), ("yellow_flower", "dandelion")]
        {
            assert_eq!(canonical_short(fold), holder_name);
            for name in [fold.to_string(), format!("minecraft:{fold}")] {
                let aux = stew_flower_aux(&name)
                    .unwrap_or_else(|| panic!("{name} has no aux"));
                assert_eq!(
                    Some(aux),
                    stew_flower_aux(holder_name),
                    "{name}"
                );
                assert_eq!(
                    stew_aux_effect(aux),
                    bedrock_stew_effect(&name),
                    "{name}"
                );
            }
        }
        // Near misses of the fold arms mint no aux: the
        // arms are exact literals, not prefix/suffix rules.
        for name in [
            "tulips",
            "minecraft:tulips",
            "yellow_flowers",
            "minecraft:yellow_flowers",
            "yellow",
            "flower",
            "red_flower",
            "minecraft:red_flower",
        ] {
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
    }

    #[test]
    fn bedrock_short_length_gate_keeps_boundary_semantics() {
        // Regression guard for `bedrock_short`'s length
        // gate (exact accepted lengths, refuse past 28):
        // derive both bounds from the tables instead of
        // restating them, so a holder or fold whose
        // bare/prefixed form falls outside the gate fails
        // here rather than being gated out silently. (The
        // exact length set itself is pinned by
        // `exact_length_gate_refuses_only_dead_lengths`.)
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        let shortest = shorts.iter().map(|s| s.len()).min().unwrap();
        let longest = shorts.iter().map(|s| s.len()).max().unwrap();
        // Shortest accepted prefixed id is 15 bytes, so
        // no shorter name can be an accepted prefixed
        // form; longest is 28, the gate's ceiling.
        assert_eq!("minecraft:".len() + shortest, 15);
        assert_eq!("minecraft:".len() + longest, 28);
        // Every accepted form still resolves through the
        // gate, bare and prefixed (golden_dandelion
        // canonical-only, as at every boundary).
        for short in &shorts {
            assert!(
                canonical_stew_flower(short).is_some(),
                "{short}"
            );
            assert_eq!(
                canonical_stew_flower(&format!("minecraft:{short}")),
                canonical_stew_flower(short),
                "{short}"
            );
        }
        // Boundary lengths themselves: the shortest
        // prefixed forms (15) and the longest bare (18)
        // and prefixed (28) forms resolve exactly.
        for name in ["minecraft:poppy", "minecraft:tulip"] {
            assert_eq!(name.len(), 15);
            assert!(bedrock_stew_flower(name).is_some(), "{name}");
            assert!(stew_flower_aux(name).is_some(), "{name}");
        }
        assert_eq!("lily_of_the_valley".len(), 18);
        assert_eq!(
            bedrock_stew_flower("lily_of_the_valley"),
            Some("minecraft:lily_of_the_valley")
        );
        assert_eq!("minecraft:lily_of_the_valley".len(), 28);
        assert_eq!(
            bedrock_stew_flower("minecraft:lily_of_the_valley"),
            Some("minecraft:lily_of_the_valley")
        );
        // A truncated prefixed name still mints nothing:
        // at 14 bytes it is a dead length the exact gate
        // refuses at the parse, exactly as stripping it
        // to a sub-5-byte short name refused before.
        for short in &shorts {
            let truncated = format!("minecraft:{}", &short[..4]);
            assert_eq!(truncated.len(), 14);
            assert_eq!(canonical_stew_flower(&truncated), None);
            assert_eq!(bedrock_stew_flower(&truncated), None);
            assert_eq!(bedrock_stew_effect(&truncated), None);
            assert_eq!(stew_flower_aux(&truncated), None);
        }
        // Past the ceiling nothing mints a flower, effect
        // or aux, however flower-like its prefix: the
        // longest holder extended by one byte in both
        // forms, and long non-flower ids of the kind
        // crafting's stew scan probes.
        for name in [
            "minecraft:lily_of_the_valleys",
            "minecraft:golden_dandelions",
            "minecraft:enchanted_golden_apple",
            "lily_of_the_valleys",
        ] {
            assert!(name.len() > 18, "{name}");
            assert_eq!(canonical_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(stew_flower_aux(name), None, "{name}");
        }
        assert_eq!("minecraft:lily_of_the_valleys".len(), 29);
    }

    #[test]
    fn inline_entry_points_agree_across_the_whole_matrix() {
        // Regression guard for marking the production entry
        // points `#[inline]` for their cross-crate callers:
        // inlining must not change any boundary's answer, so
        // derive the full matrix from the tables -- every
        // holder and both Bedrock folds, bare and prefixed --
        // and pin canonical / bedrock flower / bedrock
        // effect / aux against each other in one place.
        let mut cases: Vec<(&str, &str)> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                (flower.strip_prefix("minecraft:").unwrap(), flower)
            })
            .collect();
        cases.extend([
            ("tulip", "minecraft:red_tulip"),
            ("yellow_flower", "minecraft:dandelion"),
        ]);
        for (short, stored) in cases {
            for name in
                [short.to_string(), format!("minecraft:{short}")]
            {
                assert_eq!(
                    canonical_stew_flower(&name),
                    Some(stored),
                    "{name}"
                );
                let bedrock =
                    (stored != STEW_POST_12150_FLOWER).then_some(stored);
                assert_eq!(bedrock_stew_flower(&name), bedrock, "{name}");
                assert_eq!(
                    bedrock_stew_effect(&name),
                    bedrock.and_then(stew_effect),
                    "{name}"
                );
                assert_eq!(
                    stew_flower_aux(&name),
                    bedrock.and_then(stew_flower_aux),
                    "{name}"
                );
                if let Some(aux) = stew_flower_aux(&name) {
                    assert_eq!(
                        stew_aux_effect(aux),
                        bedrock_stew_effect(&name),
                        "{name} aux {aux}"
                    );
                    assert!(
                        stew_aux_flower(aux).is_some(),
                        "{name} aux {aux}"
                    );
                }
            }
        }
    }

    #[test]
    fn dispatch_rows_are_the_one_static_table() {
        // Regression guard for dispatching into
        // `FLOWER_STEW_EFFECTS_ROWS` (one `static` table)
        // instead of `&FLOWER_STEW_EFFECTS[i]` (a `const`,
        // which each use site may materialise as its own
        // 17-row copy for the reference to point into, on
        // every holder/aux probe): the static must carry
        // exactly the pub const's rows -- it is initialised
        // from it, so any future hand-listing that drifts
        // fails here -- and every dispatch arm must hand
        // back the row of that one table, by pointer, the
        // identity the const form could not pin. The aux
        // carrier table is likewise one `static` whose rows
        // `stew_aux_flower` reads in place.
        assert_eq!(FLOWER_STEW_EFFECTS_ROWS, FLOWER_STEW_EFFECTS);
        for (index, row) in FLOWER_STEW_EFFECTS_ROWS.iter().enumerate() {
            let short = row.0.strip_prefix("minecraft:").unwrap();
            let found = holder_canonical(short)
                .unwrap_or_else(|| panic!("{short} has no holder arm"));
            assert!(
                std::ptr::eq(found, row),
                "{short} dispatched to a copy, not static row {index}"
            );
            // Repeated probes return the same row, never a
            // fresh materialisation.
            assert!(std::ptr::eq(
                holder_canonical(short).unwrap(),
                found
            ));
        }
        // The two Bedrock fold arms land on their holder's
        // static row, not on copies of it.
        assert!(std::ptr::eq(
            holder_canonical("yellow_flower").unwrap(),
            &FLOWER_STEW_EFFECTS_ROWS[0]
        ));
        assert!(std::ptr::eq(
            holder_canonical("tulip").unwrap(),
            &FLOWER_STEW_EFFECTS_ROWS[5]
        ));
        // Aux rows are read from the one static carrier:
        // each aux returns that row's exact string slice.
        for (aux, flower) in STEW_AUX_FLOWERS.iter().enumerate() {
            let found = stew_aux_flower(aux as u32).unwrap();
            assert_eq!(found, *flower, "aux {aux}");
            assert_eq!(found.as_ptr(), flower.as_ptr(), "aux {aux}");
            assert_eq!(found.len(), flower.len(), "aux {aux}");
        }
    }

    #[test]
    fn parse_gate_and_row_identity_skip_dead_dispatch() {
        // Regression guard for `bedrock_short` answering
        // `None` (instead of an empty/long short name the
        // dispatch could only reject) and for
        // `bedrock_holder` excluding post-1.21.50 at its
        // first byte instead of a flower-id string compare.
        // Derive the gate bounds from the table, folds
        // included, so a holder outside them fails here.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        let shortest = shorts.iter().map(|s| s.len()).min().unwrap();
        let longest = shorts.iter().map(|s| s.len()).max().unwrap();
        assert_eq!((shortest, longest), (5, 18));
        assert_eq!("minecraft:".len() + longest, 28);
        // Every accepted form parses to its short name.
        for short in &shorts {
            assert_eq!(bedrock_short(short), Some(*short), "{short}");
            assert_eq!(
                bedrock_short(&format!("minecraft:{short}")),
                Some(*short),
                "{short}"
            );
        }
        // No accepted form has these shapes, so the parse
        // itself refuses them and no entry point dispatches:
        // under the shortest bare name, past the longest
        // prefixed id, and bare names too long to be bare
        // without the prefix (19..=28), flower-like or not.
        for name in [
            "",
            "egg",
            "eggs",
            "minecraft:lily_of_the_valleys",
            "minecraft:enchanted_golden_apple",
            "lily_of_the_valleys",
            "enchanted_golden_apple",
            "closed_eyeblossomsx",
        ] {
            assert_eq!(bedrock_short(name), None, "{name:?}");
            assert_eq!(canonical_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_effect(name), None, "{name:?}");
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
        // Row 16 is the post-1.21.50 flower `bedrock_holder`
        // excludes at the first byte, and it is the only row it
        // excludes: every other holder resolves to its own
        // static row, by pointer.
        assert_eq!(
            FLOWER_STEW_EFFECTS_ROWS[16].0,
            STEW_POST_12150_FLOWER
        );
        for (index, row) in FLOWER_STEW_EFFECTS_ROWS.iter().enumerate() {
            let short = row.0.strip_prefix("minecraft:").unwrap();
            if row.0 == STEW_POST_12150_FLOWER {
                assert_eq!(index, 16);
                assert_eq!(bedrock_holder(short), None, "{short}");
            } else {
                assert!(
                    std::ptr::eq(bedrock_holder(short).unwrap(), row),
                    "{short} is not static row {index}"
                );
            }
        }
        // The identity exclusion must not widen to the
        // nearest flowers: `dandelion` is
        // golden_dandelion's suffix, and the eyeblossoms
        // are the other long ids beside it in the table.
        assert!(STEW_POST_12150_FLOWER.ends_with("dandelion"));
        for name in [
            "open_eyeblossom",
            "minecraft:open_eyeblossom",
            "dandelion",
            "minecraft:dandelion",
            "yellow_flower",
        ] {
            assert!(bedrock_stew_flower(name).is_some(), "{name}");
            assert!(bedrock_stew_effect(name).is_some(), "{name}");
        }
        for name in ["golden_dandelion", "minecraft:golden_dandelion"] {
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(
                canonical_stew_flower(name),
                Some(STEW_POST_12150_FLOWER),
                "{name}"
            );
        }
    }

    #[test]
    fn exact_length_gate_refuses_only_dead_lengths() {
        // Regression guard for tightening `bedrock_short`
        // from a 5..=28 range gate to the exact accepted
        // length set: lengths 7, 8, 14 and 24 are neither
        // a bare nor a prefixed accepted form, yet the
        // range gate handed them to `strip_prefix` and/or
        // the dispatch for a certain `None`. Derive the
        // accepted set from the table and folds, pin it
        // to the gate's set (a holder/fold of a new length
        // fails here until the gate learns it, instead of
        // being gated out silently), and pin that the
        // parse itself -- not just the entry points --
        // refuses every dead length, while no accepted
        // length is blanket-refused.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        let accepted: std::collections::BTreeSet<usize> = shorts
            .iter()
            .flat_map(|short| [short.len(), short.len() + 10])
            .collect();
        assert_eq!(
            accepted.iter().copied().collect::<Vec<_>>(),
            [
                5, 6, 9, 10, 11, 12, 13, 15, 16, 17, 18, 19, 20, 21,
                22, 23, 25, 26, 27, 28
            ]
        );
        for len in 0..=32usize {
            let filler = "a".repeat(len);
            if accepted.contains(&len) {
                // Some form of this length parses: bare
                // filler, or prefixed filler where only
                // the prefixed form can be accepted.
                let prefixed_parses = len >= 10
                    && bedrock_short(&format!(
                        "minecraft:{}",
                        "a".repeat(len - 10)
                    ))
                    .is_some();
                assert!(
                    bedrock_short(&filler).is_some() || prefixed_parses,
                    "accepted length {len} blanket-refused"
                );
            } else {
                assert_eq!(bedrock_short(&filler), None, "len {len}");
                if len >= 10 {
                    let prefixed =
                        format!("minecraft:{}", "a".repeat(len - 10));
                    assert_eq!(
                        bedrock_short(&prefixed),
                        None,
                        "prefixed len {len}"
                    );
                }
                assert_eq!(canonical_stew_flower(&filler), None);
                assert_eq!(bedrock_stew_flower(&filler), None);
                assert_eq!(bedrock_stew_effect(&filler), None);
                assert_eq!(stew_flower_aux(&filler), None);
            }
        }
        // Every real accepted form still parses to its
        // exact short name, bare and prefixed.
        for short in &shorts {
            assert_eq!(bedrock_short(short), Some(*short), "{short}");
            assert_eq!(
                bedrock_short(&format!("minecraft:{short}")),
                Some(*short),
                "{short}"
            );
        }
        // The dead lengths inside the old range, as the
        // grid non-flowers crafting's stew scan probes:
        // refused at the parse, minting nothing anywhere.
        for name in [
            "chicken",
            "porkchop",
            "cooked_chicken",
            "minecraft:beef",
            "minecraft:cooked_chicken",
        ] {
            assert!(
                !accepted.contains(&name.len()),
                "{name} len {}",
                name.len()
            );
            assert_eq!(bedrock_short(name), None, "{name}");
            assert_eq!(canonical_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(stew_flower_aux(name), None, "{name}");
        }
        // The 15/16 overlap still routes both ways, and a
        // prefixed dead short (17/18 total, stripping to
        // 7/8) still mints nothing.
        assert_eq!(
            bedrock_short("open_eyeblossom"),
            Some("open_eyeblossom")
        );
        assert_eq!(
            bedrock_short("golden_dandelion"),
            Some("golden_dandelion")
        );
        assert_eq!(bedrock_short("minecraft:poppy"), Some("poppy"));
        assert_eq!(bedrock_short("minecraft:allium"), Some("allium"));
        for name in ["minecraft:chicken", "minecraft:porkchop"] {
            assert_eq!(canonical_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(stew_flower_aux(name), None, "{name}");
        }
    }

    #[test]
    fn aux_effect_table_is_the_indexed_holder_rows() {
        // Regression guard for `stew_aux_effect` reading
        // one bounds-checked indexed load from
        // `STEW_AUX_EFFECTS` instead of a 13-arm match
        // returning a holder-row reference: the table's
        // entries are read out of `FLOWER_STEW_EFFECTS`
        // by row index, so only their aux *order* can
        // desync. Derive every entry from
        // `STEW_AUX_FLOWERS` through the name path -- a
        // swapped entry between same-tick rows (dandelion
        // / blue_orchid, both saturation 7t) is caught by
        // the effect slice identity, not just its value.
        assert_eq!(STEW_AUX_EFFECTS.len(), STEW_AUX_FLOWERS.len());
        for (aux, flower) in STEW_AUX_FLOWERS.iter().enumerate() {
            let holder_name = canonical_short(flower);
            let expected = holder_effect(holder_name)
                .unwrap_or_else(|| panic!("aux {aux} {flower}"));
            assert_eq!(STEW_AUX_EFFECTS[aux], expected, "aux {aux}");
            assert_eq!(
                stew_aux_effect(aux as u32),
                Some(expected),
                "aux {aux}"
            );
            let row_effect = holder(holder_name).unwrap().1;
            assert_eq!(
                STEW_AUX_EFFECTS[aux].0.as_ptr(),
                row_effect.as_ptr(),
                "aux {aux} {flower} effect is not the holder row's"
            );
            assert_eq!(
                STEW_AUX_EFFECTS[aux].0.len(),
                row_effect.len(),
                "aux {aux} {flower}"
            );
        }
        // Past the table the indexed load mints nothing:
        // no clamp to the last entry, no wrap onto aux 0.
        for aux in [
            STEW_AUX_EFFECTS.len() as u32,
            STEW_AUX_EFFECTS.len() as u32 + 1,
            u32::MAX - 1,
            u32::MAX,
        ] {
            assert_eq!(stew_aux_effect(aux), None, "aux {aux}");
        }
    }

    #[test]
    fn first_byte_dispatch_never_accepts_on_the_byte_alone() {
        // Regression guard for `holder_canonical` keying
        // on the first byte before matching the whole
        // name inside that byte's group (the flat match
        // compared the six 11-byte holders in sequence):
        // the byte is a dispatch key only, so every
        // holder and fold still resolves to its exact
        // row, while a name sharing a holder's first
        // byte and length -- or carrying another
        // holder's first byte -- stays `None` at the
        // dispatch and at every entry point resolving
        // through it. Expectations derive from the
        // table plus the two folds, so a holder filed
        // under the wrong byte fails here too.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        for short in &shorts {
            let holder_name = canonical_short(short);
            let expected = holder(holder_name)
                .unwrap_or_else(|| panic!("{short} has no holder"));
            assert_eq!(
                holder_canonical(short),
                Some(expected),
                "{short}"
            );
            // Same first byte, same length, last byte
            // changed: inside the right group, still not
            // the holder.
            let mut near = short.as_bytes().to_vec();
            let last = near.len() - 1;
            near[last] = if near[last] == b'x' { b'z' } else { b'x' };
            let near = String::from_utf8(near).unwrap();
            assert_eq!(holder_canonical(&near), None, "{near}");
            assert_eq!(canonical_stew_flower(&near), None, "{near}");
            assert_eq!(bedrock_stew_flower(&near), None, "{near}");
            assert_eq!(bedrock_stew_effect(&near), None, "{near}");
            // Another holder's first byte on this name:
            // dispatched to that byte's group, where the
            // whole-name match must still refuse it.
            let mut swapped = short.as_bytes().to_vec();
            swapped[0] = if swapped[0] == b'p' { b'd' } else { b'p' };
            let swapped = String::from_utf8(swapped).unwrap();
            assert_eq!(holder_canonical(&swapped), None, "{swapped}");
            assert_eq!(
                bedrock_stew_effect(&swapped),
                None,
                "{swapped}"
            );
            // Uppercase first byte is a different byte:
            // no case folding at the dispatch.
            let mut upper = short.as_bytes().to_vec();
            upper[0] = upper[0].to_ascii_uppercase();
            let upper = String::from_utf8(upper).unwrap();
            assert_eq!(holder_canonical(&upper), None, "{upper}");
        }
        // No first byte, a lone holder byte, and a
        // multi-byte first character (whose first byte
        // starts no holder) all answer `None`, never a
        // panic on the byte read.
        for name in ["", "p", "d", "éoppy", "ßpoppy"] {
            assert_eq!(holder_canonical(name), None, "{name:?}");
            assert_eq!(canonical_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_effect(name), None, "{name:?}");
        }
        // The 11-byte non-holders the flat match paid
        // six compares for stay refused through the
        // prefixed form crafting actually probes.
        for name in [
            "minecraft:cooked_beef",
            "minecraft:golden_appl",
            "minecraft:iron_ingotx",
        ] {
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
        }
    }

    #[test]
    fn aux_first_byte_dispatch_never_accepts_on_the_byte_alone() {
        // Regression guard for `stew_flower_aux` keying on
        // the first byte before matching the whole name
        // inside that byte's group (the flat match compared
        // its six 11-byte arms in sequence): the byte is a
        // dispatch key only, so every aux row, tulip colour
        // and fold still resolves to its exact aux, while a
        // name sharing an arm's first byte and length -- or
        // carrying another arm's first byte -- mints no
        // aux. Expectations derive from the tables, so an
        // arm filed under the wrong byte fails here too.
        let tulip_aux = STEW_AUX_FLOWERS
            .iter()
            .position(|&flower| flower == "tulip")
            .unwrap() as u32;
        let mut cases: Vec<(&str, u32)> = STEW_AUX_FLOWERS
            .iter()
            .enumerate()
            .map(|(aux, &flower)| (flower, aux as u32))
            .collect();
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            let short = flower.strip_prefix("minecraft:").unwrap();
            if is_tulip_colour(short) {
                cases.push((short, tulip_aux));
            }
        }
        cases.push((
            "yellow_flower",
            STEW_AUX_FLOWERS
                .iter()
                .position(|&flower| flower == "dandelion")
                .unwrap() as u32,
        ));
        for (short, aux) in &cases {
            assert_eq!(stew_flower_aux(short), Some(*aux), "{short}");
            assert_eq!(
                stew_flower_aux(&format!("minecraft:{short}")),
                Some(*aux),
                "{short}"
            );
            // Same first byte, same length, last byte
            // changed: inside the right group, still not
            // the arm.
            let mut near = short.as_bytes().to_vec();
            let last = near.len() - 1;
            near[last] = if near[last] == b'x' { b'z' } else { b'x' };
            let near = String::from_utf8(near).unwrap();
            assert_eq!(stew_flower_aux(&near), None, "{near}");
            assert_eq!(
                stew_flower_aux(&format!("minecraft:{near}")),
                None,
                "{near}"
            );
            // Another arm's first byte on this name:
            // dispatched to that byte's group, where the
            // whole-name match must still refuse it.
            let mut swapped = short.as_bytes().to_vec();
            swapped[0] = if swapped[0] == b'p' { b'd' } else { b'p' };
            let swapped = String::from_utf8(swapped).unwrap();
            assert_eq!(stew_flower_aux(&swapped), None, "{swapped}");
            // Uppercase first byte is a different byte:
            // no case folding at the dispatch.
            let mut upper = short.as_bytes().to_vec();
            upper[0] = upper[0].to_ascii_uppercase();
            let upper = String::from_utf8(upper).unwrap();
            assert_eq!(stew_flower_aux(&upper), None, "{upper}");
        }
        // A first byte starting no aux arm answers `None`
        // at the byte dispatch: post-1.21.50
        // golden_dandelion (`g`) in both forms, a
        // multi-byte first character, and the 11-byte
        // non-holders the flat match paid six compares
        // for, in the prefixed form crafting probes.
        for name in [
            "golden_dandelion",
            "minecraft:golden_dandelion",
            "éoppy",
            "minecraft:cooked_beef",
            "minecraft:golden_appl",
            "minecraft:iron_ingotx",
            "",
            "p",
        ] {
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
    }

    #[test]
    fn w_group_second_byte_dispatch_never_accepts_on_bytes_alone() {
        // Regression guard for keying the `w` group on the
        // second byte in both dispatches
        // (`holder_canonical`, `stew_flower_aux`):
        // `white_tulip`/`wither_rose` were the one pair
        // sharing first byte and length, so they alone paid
        // two candidate compares. Derive that premise from
        // the table plus folds -- exactly one such pair,
        // separated by its second byte -- so a future
        // holder creating another same-byte, same-length
        // collision (or joining the `w` group) fails here
        // instead of silently restoring the double compare
        // or being gated out by the `h`/`i` key.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        let mut collisions: Vec<(&str, &str)> = Vec::new();
        for (i, a) in shorts.iter().enumerate() {
            for b in &shorts[i + 1..] {
                if a.len() == b.len()
                    && a.as_bytes()[0] == b.as_bytes()[0]
                {
                    collisions.push((a, b));
                }
            }
        }
        assert_eq!(collisions, [("white_tulip", "wither_rose")]);
        assert_eq!("white_tulip".as_bytes()[1], b'h');
        assert_eq!("wither_rose".as_bytes()[1], b'i');
        // Both still resolve exactly, bare and prefixed, at
        // every entry point, to their own row/effect/aux.
        for (short, stored, effect, ticks, aux) in [
            (
                "white_tulip",
                "minecraft:white_tulip",
                "minecraft:weakness",
                140,
                stew_flower_aux("tulip").unwrap(),
            ),
            (
                "wither_rose",
                "minecraft:wither_rose",
                "minecraft:wither",
                140,
                9,
            ),
        ] {
            for name in
                [short.to_string(), format!("minecraft:{short}")]
            {
                assert_eq!(canonical_stew_flower(&name), Some(stored));
                assert_eq!(bedrock_stew_flower(&name), Some(stored));
                assert_eq!(
                    bedrock_stew_effect(&name),
                    Some((effect, ticks)),
                    "{name}"
                );
                assert_eq!(stew_flower_aux(&name), Some(aux), "{name}");
                assert_eq!(
                    stew_aux_effect(aux),
                    Some((effect, ticks)),
                    "{name}"
                );
            }
        }
        assert!(std::ptr::eq(
            holder_canonical("white_tulip").unwrap(),
            &FLOWER_STEW_EFFECTS_ROWS[7]
        ));
        assert!(std::ptr::eq(
            holder_canonical("wither_rose").unwrap(),
            &FLOWER_STEW_EFFECTS_ROWS[11]
        ));
        // The two dispatch bytes are keys only: same
        // `wh`/`wi` prefix and length with a changed tail,
        // each name carrying the other's second byte, an
        // 11-byte `w` non-holder, uppercase second bytes,
        // and truncated `w` forms mint nothing anywhere
        // and never panic on the second-byte read.
        for name in [
            "white_tulix",
            "wither_rosx",
            "wiite_tulip",
            "whther_rose",
            "wheat_seeds",
            "wHite_tulip",
            "wIther_rose",
            "w",
            "wh",
            "wi",
            "white",
            "wither",
        ] {
            for probe in
                [name.to_string(), format!("minecraft:{name}")]
            {
                assert_eq!(
                    canonical_stew_flower(&probe),
                    None,
                    "{probe:?}"
                );
                assert_eq!(
                    bedrock_stew_flower(&probe),
                    None,
                    "{probe:?}"
                );
                assert_eq!(
                    bedrock_stew_effect(&probe),
                    None,
                    "{probe:?}"
                );
                assert_eq!(stew_flower_aux(&probe), None, "{probe:?}");
            }
            assert_eq!(holder_canonical(name), None, "{name:?}");
        }
    }

    #[test]
    fn deferred_prefix_verification_keeps_bedrock_boundary() {
        // Regression guard for `bedrock_candidate` flagging
        // a prefixed name's suffix unverified so every
        // entry point (`bedrock_holder_item`,
        // `canonical_stew_flower`, `stew_flower_aux`)
        // compares the `minecraft:` prefix only after a
        // holder/aux matched (a prefixed non-flower paid
        // that 10-byte compare before the dispatch
        // refused it): the candidate
        // forms, the 15/16 first-byte partition premise,
        // and every refusal the immediate parse made must
        // survive the reordering. Expectations derive
        // from the table plus folds.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        // The partition premise: bare 15/16-byte holders
        // never start with `m` (so an `m`-starting name of
        // that length can only be prefixed), and the
        // shorts whose prefixed forms are 15/16 bytes are
        // exactly the 5/6-byte ones.
        let bare_overlap: Vec<&str> = shorts
            .iter()
            .copied()
            .filter(|short| matches!(short.len(), 15 | 16))
            .collect();
        assert_eq!(
            bare_overlap,
            ["open_eyeblossom", "golden_dandelion"]
        );
        assert!(bare_overlap
            .iter()
            .all(|short| !short.starts_with('m')));
        let prefixed_overlap: Vec<&str> = shorts
            .iter()
            .copied()
            .filter(|short| matches!(short.len(), 5 | 6))
            .collect();
        assert_eq!(
            prefixed_overlap,
            ["poppy", "allium", "tulip"]
        );
        for short in &shorts {
            // Bare candidates need no verification;
            // prefixed candidates are the suffix, flagged.
            assert_eq!(
                bedrock_candidate(short),
                Some((*short, false)),
                "{short}"
            );
            let prefixed = format!("minecraft:{short}");
            assert_eq!(
                bedrock_candidate(&prefixed),
                Some((*short, true)),
                "{prefixed}"
            );
            assert_eq!(
                bedrock_short(&prefixed),
                Some(*short),
                "{prefixed}"
            );
            // A same-length foreign prefix on a real
            // holder suffix is refused at the deferred
            // verification (or, when it does not start
            // with `m` at 15/16 bytes, at the dispatch) --
            // never minted by the suffix match alone, at
            // any entry point.
            for foreign in [
                format!("minecrafx:{short}"),
                format!("xxxxxxxxxx:{short}"),
                format!("Minecraft:{short}"),
                format!("minecraft;{short}"),
            ] {
                assert_eq!(
                    bedrock_stew_flower(&foreign),
                    None,
                    "{foreign}"
                );
                assert_eq!(
                    bedrock_stew_effect(&foreign),
                    None,
                    "{foreign}"
                );
                assert_eq!(
                    canonical_stew_flower(&foreign),
                    None,
                    "{foreign}"
                );
                assert_eq!(stew_flower_aux(&foreign), None, "{foreign}");
            }
            // Exact prefix, near-miss suffix: refused by
            // the dispatch, before any verification.
            let mut near = short.as_bytes().to_vec();
            let last = near.len() - 1;
            near[last] = if near[last] == b'x' { b'z' } else { b'x' };
            let near = format!(
                "minecraft:{}",
                String::from_utf8(near).unwrap()
            );
            assert_eq!(bedrock_stew_flower(&near), None, "{near}");
            assert_eq!(bedrock_stew_effect(&near), None, "{near}");
            assert_eq!(canonical_stew_flower(&near), None, "{near}");
            assert_eq!(stew_flower_aux(&near), None, "{near}");
        }
        // Prefixed holders still land on their own static
        // row through the deferred path; golden_dandelion
        // is refused at `bedrock_holder`'s first byte
        // before verification and stays canonical-only.
        for row in FLOWER_STEW_EFFECTS_ROWS.iter() {
            let found = bedrock_holder_item(row.0);
            if row.0 == STEW_POST_12150_FLOWER {
                assert_eq!(found, None);
                assert_eq!(
                    canonical_stew_flower(row.0),
                    Some(STEW_POST_12150_FLOWER)
                );
            } else {
                assert!(std::ptr::eq(found.unwrap(), row), "{}", row.0);
            }
        }
        // The scan case the deferral exists for: prefixed
        // non-flowers candidate to their suffix unverified
        // and mint nothing; an `m`-starting 15-byte
        // non-holder candidates to its suffix too, while
        // a bare 15-byte name not starting with `m`
        // candidates whole.
        assert_eq!(
            bedrock_candidate("minecraft:cooked_beef"),
            Some(("cooked_beef", true))
        );
        assert_eq!(
            bedrock_candidate("minecraft:stone"),
            Some(("stone", true))
        );
        assert_eq!(
            bedrock_candidate("orange_tulipxxx"),
            Some(("orange_tulipxxx", false))
        );
        for name in [
            "minecraft:cooked_beef",
            "minecraft:iron_ingot",
            "minecraft:stone",
            "mushroom_stewxx",
            "orange_tulipxxx",
        ] {
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(canonical_stew_flower(name), None, "{name}");
            assert_eq!(stew_flower_aux(name), None, "{name}");
        }
        // Byte 10 inside a multi-byte character cannot
        // follow an exact ASCII prefix: no candidate, no
        // panic, nothing minted. An exact prefix before a
        // multi-byte suffix candidates and is refused by
        // the dispatch's first byte.
        for name in ["minecraft\u{e9}xxxx", "minecraft\u{e9}xxxxxxxx"] {
            assert_eq!(bedrock_candidate(name), None, "{name:?}");
            assert_eq!(bedrock_stew_effect(name), None, "{name:?}");
            assert_eq!(canonical_stew_flower(name), None, "{name:?}");
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
        assert_eq!(
            bedrock_candidate("minecraft:\u{e9}oppy"),
            Some(("\u{e9}oppy", true))
        );
        assert_eq!(bedrock_stew_effect("minecraft:\u{e9}oppy"), None);
    }

    #[test]
    fn candidate_first_byte_partition_and_prefix_check_keep_boundary() {
        // Regression guard for the 15/16-byte partition
        // reading the first byte by direct index (the
        // length arm proves the name non-empty, so
        // `first() == Some(&b'm')` was dead work) and
        // for `verify_prefix` checking the prefix with
        // boolean `starts_with` instead of building the
        // discarded `strip_prefix` remainder: every
        // overlap form must candidate exactly as
        // before, an `m`-starting foreign prefix on a
        // holder suffix must still mint nothing at any
        // entry point, and the exact prefix must still
        // accept. Expectations derive from the table
        // plus folds.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        // Bare 15/16-byte holders never start with `m`:
        // they candidate whole and unflagged, and the
        // boolean prefix check is never consulted.
        let bare_overlap: Vec<&str> = shorts
            .iter()
            .copied()
            .filter(|short| matches!(short.len(), 15 | 16))
            .collect();
        assert_eq!(
            bare_overlap,
            ["open_eyeblossom", "golden_dandelion"]
        );
        for short in &bare_overlap {
            assert_ne!(short.as_bytes()[0], b'm', "{short}");
            assert_eq!(
                bedrock_candidate(short),
                Some((*short, false)),
                "{short}"
            );
            assert_eq!(verify_prefix(short, false), Some(()));
        }
        // The 5/6-byte shorts are the ones whose
        // prefixed forms land on 15/16 bytes: exact
        // prefix candidates to the suffix, flagged, and
        // verifies; an `m`-starting foreign prefix of
        // the same length candidates identically but
        // fails the boolean check and mints nothing.
        let prefixed_overlap: Vec<&str> = shorts
            .iter()
            .copied()
            .filter(|short| matches!(short.len(), 5 | 6))
            .collect();
        assert_eq!(prefixed_overlap, ["poppy", "allium", "tulip"]);
        for short in &prefixed_overlap {
            let prefixed = format!("minecraft:{short}");
            assert!(matches!(prefixed.len(), 15 | 16), "{prefixed}");
            assert_eq!(
                bedrock_candidate(&prefixed),
                Some((*short, true)),
                "{prefixed}"
            );
            assert_eq!(verify_prefix(&prefixed, true), Some(()));
            assert!(canonical_stew_flower(&prefixed).is_some());
            assert!(bedrock_stew_effect(&prefixed).is_some());
            assert!(stew_flower_aux(&prefixed).is_some());
            for foreign in [
                format!("minecrafx:{short}"),
                format!("minecraft;{short}"),
                format!("minecraftx{short}"),
            ] {
                assert_eq!(foreign.len(), prefixed.len(), "{foreign}");
                assert_eq!(foreign.as_bytes()[0], b'm', "{foreign}");
                assert_eq!(
                    bedrock_candidate(&foreign),
                    Some((*short, true)),
                    "{foreign}"
                );
                assert_eq!(verify_prefix(&foreign, true), None);
                assert_eq!(
                    canonical_stew_flower(&foreign),
                    None,
                    "{foreign}"
                );
                assert_eq!(
                    bedrock_stew_flower(&foreign),
                    None,
                    "{foreign}"
                );
                assert_eq!(
                    bedrock_stew_effect(&foreign),
                    None,
                    "{foreign}"
                );
                assert_eq!(stew_flower_aux(&foreign), None, "{foreign}");
            }
        }
        // An `m`-starting 15/16-byte non-holder
        // candidates to its suffix and mints nothing;
        // a non-`m` name of those lengths candidates
        // whole and likewise mints nothing. Neither
        // panics on the direct first-byte read.
        for name in ["mushroom_stewxx", "mushroom_stewxxx"] {
            assert!(matches!(name.len(), 15 | 16), "{name}");
            assert_eq!(
                bedrock_candidate(name),
                Some((&name[10..], true)),
                "{name}"
            );
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(stew_flower_aux(name), None, "{name}");
        }
        for name in ["orange_tulipxxx", "orange_tulipxxxx"] {
            assert!(matches!(name.len(), 15 | 16), "{name}");
            assert_eq!(
                bedrock_candidate(name),
                Some((name, false)),
                "{name}"
            );
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(canonical_stew_flower(name), None, "{name}");
        }
    }

    #[test]
    fn aux_dispatch_direct_byte_index_keeps_boundary() {
        // Regression guard for `stew_flower_aux` reading
        // its dispatch bytes by direct index (`[0]`, and
        // `[1]` in the `w` group) instead of `first()?` /
        // `get(1)`: the premise is that `bedrock_candidate`
        // only returns short names of at least 5 bytes, so
        // both indexes are in bounds on every path reaching
        // the dispatch, and empty/truncated names are
        // refused at the candidate parse before any index.
        // Derive the cases from the tables (aux rows, tulip
        // colours, the `yellow_flower` fold) so a row
        // outside the premise fails here instead of
        // panicking in production.
        let tulip_aux = STEW_AUX_FLOWERS
            .iter()
            .position(|&flower| flower == "tulip")
            .unwrap() as u32;
        let mut cases: Vec<(&str, u32)> = STEW_AUX_FLOWERS
            .iter()
            .enumerate()
            .map(|(aux, &flower)| (flower, aux as u32))
            .collect();
        for (flower, _, _) in FLOWER_STEW_EFFECTS {
            let short = flower.strip_prefix("minecraft:").unwrap();
            if is_tulip_colour(short) {
                cases.push((short, tulip_aux));
            }
        }
        cases.push((
            "yellow_flower",
            STEW_AUX_FLOWERS
                .iter()
                .position(|&flower| flower == "dandelion")
                .unwrap() as u32,
        ));
        for (short, aux) in &cases {
            // The premise, bare and prefixed: the
            // candidate short name is never shorter than
            // 5 bytes, so `[0]` and `[1]` cannot panic.
            for name in
                [short.to_string(), format!("minecraft:{short}")]
            {
                let (candidate, _) =
                    bedrock_candidate(&name).unwrap();
                assert_eq!(candidate, *short, "{name}");
                assert!(candidate.len() >= 5, "{name}");
                assert_eq!(stew_flower_aux(&name), Some(*aux), "{name}");
            }
            // Every proper truncation, bare and prefixed,
            // mints nothing and never panics on the direct
            // index -- including the sub-5-byte forms the
            // candidate parse refuses outright.
            for cut in 0..short.len() {
                let truncated = &short[..cut];
                assert_eq!(
                    stew_flower_aux(truncated),
                    None,
                    "{truncated:?}"
                );
                assert_eq!(
                    stew_flower_aux(&format!(
                        "minecraft:{truncated}"
                    )),
                    None,
                    "minecraft:{truncated}"
                );
            }
            // A foreign prefix on the full name still
            // reaches the dispatch, matches the arm, and
            // is refused at prefix verification.
            assert_eq!(
                stew_flower_aux(&format!("minecrafx:{short}")),
                None,
                "{short}"
            );
        }
        // The `w` group second-byte index in particular:
        // truncated `w` forms and the post-1.21.50 flower
        // (no aux arm) answer `None`, never a panic.
        for name in [
            "",
            "w",
            "wh",
            "wi",
            "white",
            "wither",
            "golden_dandelion",
            "minecraft:golden_dandelion",
        ] {
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
    }

    #[test]
    fn holder_dispatch_direct_byte_index_keeps_boundary() {
        // Regression guard for `holder_canonical` reading
        // its dispatch bytes by direct index (`[0]`, and
        // `[1]` in the `w` group) behind a `len() < 5`
        // guard instead of `first()?` / `get(1)`: the
        // premise is that every holder and fold name is
        // at least 5 bytes, so a shorter name matches no
        // arm and the guard's `None` is the answer the
        // `Option` forms gave, and past the guard both
        // indexes are in bounds. Derive the names and
        // every expected row from the table and folds
        // (a linear search, independent of the dispatch)
        // so a row outside the premise fails here instead
        // of panicking or silently answering `None`.
        let expected = |name: &str| {
            let canonical = match name {
                "tulip" => "red_tulip",
                "yellow_flower" => "dandelion",
                other => other,
            };
            FLOWER_STEW_EFFECTS_ROWS.iter().find(|row| {
                row.0.strip_prefix("minecraft:") == Some(canonical)
            })
        };
        let check = |name: &str| match (
            holder_canonical(name),
            expected(name),
        ) {
            (Some(found), Some(want)) => assert!(
                std::ptr::eq(found, want),
                "{name:?}"
            ),
            (None, None) => {}
            (found, want) => panic!(
                "{name:?}: dispatch {found:?}, table {want:?}"
            ),
        };
        let mut names: Vec<String> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|(flower, _, _)| {
                flower
                    .strip_prefix("minecraft:")
                    .unwrap()
                    .to_string()
            })
            .collect();
        names.push("tulip".to_string());
        names.push("yellow_flower".to_string());
        for name in &names {
            // The premise: no holder/fold name is shorter
            // than the guard, so the guard refuses only
            // names no arm could match.
            assert!(name.len() >= 5, "{name}");
            check(name);
            // Every proper truncation -- including the
            // sub-5-byte forms the guard refuses outright
            // and the `w` forms whose second byte the
            // dispatch indexes -- answers exactly as the
            // table search does, never a panic.
            for cut in 0..name.len() {
                check(&name[..cut]);
            }
            check(&format!("{name}s"));
        }
        // Truncated and near-miss `w` forms in particular:
        // the second-byte index separates `white_tulip`
        // from `wither_rose` only past the guard.
        for name in [
            "",
            "w",
            "wh",
            "wi",
            "white",
            "wither",
            "wheat_seeds",
            "white_tulipx",
            "wither_rosex",
        ] {
            check(name);
        }
    }

    #[test]
    fn holder_dispatch_skips_redundant_length_guard() {
        // Regression guard for production resolving
        // through the unguarded `holder_dispatch` instead
        // of re-paying `holder_canonical`'s `len() < 5`
        // compare-and-branch on every probe: the premise
        // is that `bedrock_candidate` -- the only parse
        // production reaches the dispatch through --
        // never returns a short name under 5 bytes, so
        // the dispatch's direct `[0]` / `[1]` indexes
        // cannot panic and its answer is the guarded
        // form's. Derive the premise over every length
        // and form, not just the holders, so a candidate
        // change admitting a shorter short name fails
        // here instead of panicking in production.
        for len in 0..=32usize {
            for name in [
                "a".repeat(len),
                "m".repeat(len),
                format!("minecraft:{}", "a".repeat(len)),
                format!("minecrafx:{}", "w".repeat(len)),
            ] {
                if let Some((short, _)) = bedrock_candidate(&name) {
                    assert!(
                        short.len() >= 5,
                        "{name:?} candidates to {short:?}"
                    );
                    // Past the premise, guarded and
                    // unguarded dispatch agree by row
                    // identity, hit or miss.
                    match (
                        holder_dispatch(short),
                        holder_canonical(short),
                    ) {
                        (Some(a), Some(b)) => {
                            assert!(std::ptr::eq(a, b), "{short:?}")
                        }
                        (None, None) => {}
                        (a, b) => panic!(
                            "{short:?}: dispatch {a:?}, \
                             guarded {b:?}"
                        ),
                    }
                }
            }
        }
        // Every holder and fold still resolves through
        // the unguarded dispatch to its guarded row, and
        // a same-length near-miss still misses both.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        for short in &shorts {
            assert!(short.len() >= 5, "{short}");
            assert!(std::ptr::eq(
                holder_dispatch(short).unwrap(),
                holder_canonical(short).unwrap()
            ));
            let mut near = short.as_bytes().to_vec();
            let last = near.len() - 1;
            near[last] = if near[last] == b'x' { b'z' } else { b'x' };
            let near = String::from_utf8(near).unwrap();
            assert_eq!(holder_dispatch(&near), None, "{near}");
            assert_eq!(holder_canonical(&near), None, "{near}");
            // Sub-5-byte truncations mint nothing at any
            // entry point and never reach the unguarded
            // dispatch's indexes.
            for cut in 0..5 {
                let truncated = &short[..cut];
                assert_eq!(holder_canonical(truncated), None);
                for probe in [
                    truncated.to_string(),
                    format!("minecraft:{truncated}"),
                ] {
                    assert_eq!(
                        canonical_stew_flower(&probe),
                        None,
                        "{probe:?}"
                    );
                    assert_eq!(
                        bedrock_stew_flower(&probe),
                        None,
                        "{probe:?}"
                    );
                    assert_eq!(
                        bedrock_stew_effect(&probe),
                        None,
                        "{probe:?}"
                    );
                    assert_eq!(
                        stew_flower_aux(&probe),
                        None,
                        "{probe:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn bedrock_holder_refuses_post_12150_at_first_byte() {
        // Regression guard for `bedrock_holder` refusing
        // the post-1.21.50 flower at the short name's
        // first byte instead of dispatching and then
        // filtering the returned row by pointer identity
        // (that compare and the `Option::filter` logic
        // around it ran on every Bedrock probe, hit or
        // miss, and golden_dandelion paid the whole
        // dispatch only to be filtered out): the premise
        // is that golden_dandelion is the only holder or
        // fold whose short name starts with `g`, so every
        // `g`-starting candidate is already `None` in the
        // Bedrock set. Derive the premise from the table
        // and folds, so a future `g` holder fails here
        // instead of being silently refused.
        let mut shorts: Vec<&str> = FLOWER_STEW_EFFECTS
            .iter()
            .map(|&(flower, _, _)| {
                flower.strip_prefix("minecraft:").unwrap()
            })
            .collect();
        shorts.extend(["tulip", "yellow_flower"]);
        let g_shorts: Vec<&str> = shorts
            .iter()
            .copied()
            .filter(|short| short.as_bytes()[0] == b'g')
            .collect();
        assert_eq!(g_shorts, ["golden_dandelion"]);
        assert_eq!(
            format!("minecraft:{}", g_shorts[0]),
            STEW_POST_12150_FLOWER
        );
        // Every `g`-starting candidate of candidate length
        // is refused by `bedrock_holder` itself and mints
        // nothing at any Bedrock entry point, the exact
        // flower and same-length near-misses alike.
        for name in [
            "golden_dandelion",
            "golden_dandeliox",
            "golden_apple",
            "glow_berries",
            "grass_block",
            "gunpowder",
            "gravelx",
        ] {
            assert!(name.len() >= 5, "{name}");
            assert_eq!(bedrock_holder(name), None, "{name}");
            assert_eq!(bedrock_stew_flower(name), None, "{name}");
            assert_eq!(bedrock_stew_effect(name), None, "{name}");
            assert_eq!(stew_flower_aux(name), None, "{name}");
            if name != "golden_dandelion" {
                assert_eq!(canonical_stew_flower(name), None, "{name}");
            }
        }
        // The exclusion is Bedrock-only: canonical still
        // resolves the exact flower, bare and prefixed,
        // and a foreign prefix still mints nothing.
        assert_eq!(
            canonical_stew_flower("golden_dandelion"),
            Some(STEW_POST_12150_FLOWER)
        );
        assert_eq!(
            canonical_stew_flower(STEW_POST_12150_FLOWER),
            Some(STEW_POST_12150_FLOWER)
        );
        assert_eq!(
            bedrock_stew_flower(STEW_POST_12150_FLOWER),
            None
        );
        assert_eq!(
            bedrock_stew_effect(STEW_POST_12150_FLOWER),
            None
        );
        assert_eq!(
            canonical_stew_flower("minecrafx:golden_dandelion"),
            None
        );
        // The first-byte refusal must not widen: every
        // other holder still resolves through
        // `bedrock_holder` to its own static row, by
        // pointer, and both folds land on theirs.
        for row in FLOWER_STEW_EFFECTS_ROWS.iter() {
            if row.0 == STEW_POST_12150_FLOWER {
                continue;
            }
            let short = row.0.strip_prefix("minecraft:").unwrap();
            assert_ne!(short.as_bytes()[0], b'g', "{short}");
            assert!(
                std::ptr::eq(bedrock_holder(short).unwrap(), row),
                "{short}"
            );
        }
        assert!(std::ptr::eq(
            bedrock_holder("tulip").unwrap(),
            &FLOWER_STEW_EFFECTS_ROWS[5]
        ));
        assert!(std::ptr::eq(
            bedrock_holder("yellow_flower").unwrap(),
            &FLOWER_STEW_EFFECTS_ROWS[0]
        ));
        // Sub-candidate `g` names never reach the direct
        // first-byte index: refused at the candidate
        // parse, no panic, nothing minted.
        for name in ["", "g", "go", "gold", "minecraft:g"] {
            assert_eq!(bedrock_stew_flower(name), None, "{name:?}");
            assert_eq!(bedrock_stew_effect(name), None, "{name:?}");
            assert_eq!(stew_flower_aux(name), None, "{name:?}");
        }
    }
}

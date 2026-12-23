//! Default item abilities, shared by loot and live action-site queries (arismoko/horizon#3330).
//!
//! Bedrock status: live in `src/` via `item_can_perform`
//! (`src/items.rs`) for 10 of the 13 rows (the three
//! exceptions are named below): `shears_carve`/firestarter/brush
//! in `item_on_block`, firestarter/`shears_harvest`/
//! `trident_throw`/brush in `dispenser_action`,
//! `trident_throw`/`spyglass_scope`/`brush_brush`/
//! `fishing_rod_cast` in the server air-use match
//! (`src/server.rs`; the `item_air_use` classifier in
//! `src/items.rs` also queries `spyglass_scope` but has
//! only test callers, so it is not a live site),
//! `shears_harvest` in the
//! entity-interact arms (`src/entities.rs`,
//! `src/mob_passive.rs::interact_special`) and beehive
//! honeycomb (`src/server.rs`), `brush_brush` on the armadillo
//! (`src/entities.rs`), `firestarter_light` for TNT priming
//! (`src/server.rs`; the dead local `tnt_prime_item_cost`
//! firestarter duplicate in `src/items.rs` is deleted, and
//! the consume-vs-damage split is this table's
//! `firestarter_consumed`, read by the TNT, creeper,
//! item-on-block and dispenser arms instead of each arm
//! restating which firestarter is spent),
//! `trident_throw` for the drowned throw
//! gate (`src/mob_hostile.rs`), and `shears_dig` in tool
//! classification (`src/items.rs::tool_def`; the server's
//! held-tool tier read, `bedrock_held_tool` in
//! `crates/horizon-items/src/items.rs`, restates the
//! shears name itself instead of querying this table --
//! see the duplicate caveat below). The local item-name
//! duplicates at those sites are deleted; this table is the
//! sole owner, and `item_can_perform` passes the held name
//! through raw (no `minecraft:{short_name(..)}` rebuild), so a
//! foreign-namespace item (`example:shears`) stays false at
//! every live site instead of being erased into the vanilla
//! item, while bare/`:path` Bedrock spellings still pass.
//! Also live: `shovel_douse` (lit campfire ->
//! extinguished via `ItemOnBlock::DouseCampfire`, hand arm
//! falls through to it), `shears_remove_armor` (armored wolf
//! drops its armor, `src/entities.rs`), and
//! `firestarter_light` on a creeper (fire charge consumed,
//! flint damaged). Three rows gate no live Bedrock action:
//! `sword_sweep` is Java-only, `shears_trim` has no Bedrock
//! server arm, and `shears_disarm`'s sole query site
//! (`src/items.rs::will_destroy_effects`, tripwire) has only
//! test callers, so tripwire disarm is not wired live. All
//! three rows are still reachable through
//! the generic loot condition (`loot_query::stock_condition`
//! -> `Items::vanilla_can_perform`, ability read from the
//! loot JSON), as is every other row.
//!
//! Visibility (grep `src/` + `crates/`, production callers
//! only): this module's only `pub` surfaces are
//! `vanilla_can_perform` and `firestarter_consumed`, and
//! neither is vendored-only — both are called from the root
//! crate, so demoting either to `pub(crate)` would not
//! compile. `vanilla_can_perform` is called by
//! `src/items.rs::item_can_perform` and passed as the fn
//! pointer installed in `src/server.rs::start_server`;
//! `firestarter_consumed` is called from `item_on_block` /
//! `dispenser_action` (`src/items.rs`), creeper ignition
//! (`src/entities.rs`) and TNT priming (`src/server.rs`).
//! Everything else is already demoted: the ability/item/tag
//! constants are private, `ALL` is `#[cfg(test)]`, and
//! `Items::vanilla_can_perform` is `pub(crate)` for its sole
//! production caller, `loot_query::stock_condition` in this
//! crate (plus tests); no `src/` caller names that method.
//!
//! Duplicate caveat (grep `src/`, 2026-12-17): this table is
//! the sole owner of the ability verdicts and of the
//! consume-vs-damage split, but not yet of every firestarter
//! name recognition. The sound sites still restate the names
//! by short name (`src/items.rs::fire_starter_use_sound`,
//! `src/server.rs::play_fire_starter_sound`'s `rsplit(':')`
//! pitch check), so a foreign-namespace `example:fire_charge`
//! would pick the fire-charge sound/pitch there even though
//! it fails `firestarter_light` here; and the portal/fire
//! arm in `src/server.rs::interact_block` still compares the
//! exact `minecraft:flint_and_steel`, so the bare spelling
//! this table accepts does not ignite through that arm.
//! The held-tool tier read above (`bedrock_held_tool`)
//! likewise restates `shears` by short name: it answers
//! the canonical and bare spellings but not the
//! empty-namespace `:shears` this table accepts, so a
//! `:shears` stack classifies as shears for `shears_dig`
//! yet reads as no tool for correct-tool / mining-speed
//! purposes. Those are caller files (integrator-owned),
//! not this table; they are named here so "duplicates
//! deleted" above is not read wider than the
//! ability-gate sites it covers.
use crate::items::Items;
use horizon_world::loot::LootTags;

/// Ability names, Horizon's `ItemAbilities` constants harmonized to
/// Bedrock: plain, case-sensitive strings, exactly as loot JSON and
/// the live `item_can_perform` callers spell them. The match below
/// keys on these constants, so a rename cannot drift from the table.
/// Private: no production caller names an ability through these
/// constants (callers pass the literal / loot-JSON string), so they
/// are not a public surface.
const SWORD_SWEEP: &str = "sword_sweep";
const SHOVEL_DOUSE: &str = "shovel_douse";
const SHEARS_DIG: &str = "shears_dig";
const SHEARS_HARVEST: &str = "shears_harvest";
const SHEARS_REMOVE_ARMOR: &str = "shears_remove_armor";
const SHEARS_CARVE: &str = "shears_carve";
const SHEARS_DISARM: &str = "shears_disarm";
const SHEARS_TRIM: &str = "shears_trim";
const FISHING_ROD_CAST: &str = "fishing_rod_cast";
const TRIDENT_THROW: &str = "trident_throw";
const BRUSH_BRUSH: &str = "brush_brush";
const FIRESTARTER_LIGHT: &str = "firestarter_light";
const SPYGLASS_SCOPE: &str = "spyglass_scope";

/// Vanilla item paths for the literal branches, one owner per
/// item: `firestarter_consumed` reads `FIRE_CHARGE_ITEM` here,
/// and the fixed-length spelling literals in the
/// `firestarter_light` arm, the `is_shears` wrapper and the
/// single-ability pattern arms
/// (brush/trident/spyglass/fishing rod; see those arms for why
/// they are literals, not generic-helper checks over these
/// constants) are pinned against these constants by the corpus
/// tests, so the gate and the consume-vs-damage split cannot
/// drift apart by editing one side. Private like the ability
/// constants; the
/// tests keep spelling the canonical `minecraft:` ids
/// literally, so a typo here fails there instead of being
/// pinned by construction.
const SHEARS_ITEM: &str = "shears";
const FLINT_AND_STEEL_ITEM: &str = "flint_and_steel";
const FIRE_CHARGE_ITEM: &str = "fire_charge";
const BRUSH_ITEM: &str = "brush";
const SPYGLASS_ITEM: &str = "spyglass";
const TRIDENT_ITEM: &str = "trident";
const FISHING_ROD_ITEM: &str = "fishing_rod";

/// Tag queries for the two tag branches, Horizon's exact
/// `(registry, tag)` pairs. These were the table's last inline
/// literals: the Bedrock catalog ships no Java tag files, so
/// `loot_tags.rs` answers these two tags from its own
/// `BEDROCK_ABILITY_TAGS` fallback keyed by the same spellings --
/// a rename edited here alone would silently stop matching that
/// fallback and `shovel_douse` would go false at every live site
/// while the literal branches kept passing. Naming them beside
/// the ability/item constants makes this file the one place the
/// query is spelled; the tests keep answering only the literal
/// pairs, so a typo here fails there. Private like the rest.
const ITEM_REGISTRY: &str = "item";
const SWORDS_TAG: &str = "minecraft:swords";
const DOUSES_CAMPFIRES_TAG: &str = "minecraft:douses_campfires";

/// Every ability in the table, Horizon's declaration order.
/// Test-only: no production caller enumerates the table (live
/// sites query one ability by name), so it must not ship as a
/// public surface; the test below pins it against the match arms.
#[cfg(test)]
const ALL: [&str; 13] = [
    SWORD_SWEEP,
    SHOVEL_DOUSE,
    SHEARS_DIG,
    SHEARS_HARVEST,
    SHEARS_REMOVE_ARMOR,
    SHEARS_CARVE,
    SHEARS_DISARM,
    SHEARS_TRIM,
    FISHING_ROD_CAST,
    TRIDENT_THROW,
    BRUSH_BRUSH,
    FIRESTARTER_LIGHT,
    SPYGLASS_SCOPE,
];

/// The path candidate the literal identity is defined by,
/// compared against an item constant: `item` with a canonical
/// (`minecraft:`) or
/// empty-namespace (`:`) prefix stripped, or `item` itself (the
/// bare spelling). This is identity, not canonicalisation: the
/// candidate equals a colon-free item constant for exactly the
/// three spellings the Bedrock boundary produces (canonical,
/// bare, empty-namespace) and for nothing else -- a foreign
/// namespace (`example:shears`), a doubled colon, miscasing,
/// padding or a path segment all leave a candidate that is not
/// the constant. That is the same verdict `Identifier`
/// canonicalisation gives for these constants (the tag branches
/// below still canonicalise through `Identifier` in the tag
/// source), and the corpus test
/// `literal_identity_agrees_with_identifier_canonicalisation`
/// pins the two together, so a spelling-rule change in
/// `Identifier` fails there instead of silently splitting the
/// literal and tag branches of this one table. The previous
/// form ran full `Identifier` validation (a `:` scan plus a
/// charset scan of both namespace and path) on every literal
/// query to answer this exact-identity question; `item_on_block`
/// asks up to four abilities per classification, so that
/// validation was paid repeatedly on the live action-gate hot
/// path for a verdict two prefix compares settle. Borrowed
/// only, no allocation.
/// Test-only reference form: every production branch matches
/// fixed-length spellings instead -- shears through the
/// `is_shears` pattern wrapper, the single-ability and
/// firestarter arms through spelling patterns/literals -- so
/// this candidate strip (and its `minecraft:` prefix scan)
/// never runs on the live path. The corpus tests keep it as
/// the plain identity those forms must agree with.
#[cfg(test)]
fn item_path_candidate(item: &str) -> &str {
    item.strip_prefix("minecraft:")
        .or_else(|| item.strip_prefix(':'))
        .unwrap_or(item)
}

/// The shears identity, shared by the six shears arms: the
/// three spellings matched as patterns, like the
/// single-ability arms below, instead of the generic
/// length-difference helper the arms used before. That helper
/// dispatched on `item.len() - path.len()`, then compared a
/// prefixed spelling in two pieces (suffix, then prefix;
/// marker, then suffix); the pattern form is one length
/// dispatch plus the one fixed-length spelling compare that
/// could match (standalone `rustc -O` asm of the outlined
/// body: 37 instructions / 5 branches through the helper
/// specialised on the shears constant, 28 / 3 as patterns).
/// Shears is the first ability `item_on_block` asks of every
/// held item, so that dispatch is paid on every block
/// interaction. The dedicated wrapper keeps the six arms
/// sharing one owner instead of restating the spellings six
/// times; the bare spelling reads the item constant and the
/// prefixed spellings spell the prefix out, pinned against
/// the constant by the corpus tests like the other pattern
/// arms, so the wrapper cannot drift from `SHEARS_ITEM`.
/// `#[must_use]` like every other gate surface in this
/// file: it was the one production bool gate without it,
/// so a caller discarding its verdict compiled clean even
/// under `-D warnings`, silently ungating a shears action.
#[inline]
#[must_use]
fn is_shears(item: &str) -> bool {
    matches!(item, SHEARS_ITEM | ":shears" | "minecraft:shears")
}

/// Test-only reference form of the literal identity for an
/// arbitrary colon-free `path`: length-gated, so only a
/// spelling-length collision reaches a byte compare.
/// Production branches match their fixed spellings instead
/// (`is_shears` and the pattern/literal arms), so this generic
/// form never runs on the live path; the corpus tests keep it
/// as the length-gated identity those forms must agree with,
/// alongside the plain `item_path_candidate` identity.
/// Equivalence with the candidate form needs `path`
/// colon-free (every item constant above is; a colon-bearing
/// `path` could itself be the bare spelling the candidate
/// form strips). The difference is `wrapping_sub`: a shorter
/// item wraps near `usize::MAX` (slice lengths are at most
/// `isize::MAX`, so the wrapped value can never alias 0/1/10)
/// and lands in the wildcard. Prefixed arms compare bytes,
/// not `str` slices, so a multibyte item whose byte 10 (or
/// byte 0) is not a char boundary is a plain `false`, not a
/// panic: byte equality with the ASCII path/prefix can only
/// hold on the exact spellings.
#[cfg(test)]
fn is_vanilla_item(item: &str, path: &str) -> bool {
    match item.len().wrapping_sub(path.len()) {
        0 => item == path,
        1 => item.as_bytes()[0] == b':' && &item.as_bytes()[1..] == path.as_bytes(),
        10 => {
            &item.as_bytes()[10..] == path.as_bytes()
                && &item.as_bytes()[..10] == b"minecraft:"
        }
        _ => false,
    }
}

// The dispatch below groups abilities by length literal -- a
// pattern cannot spell `SHEARS_DIG.len()` -- so a rename that
// changes a constant's length would silently ungroup its arm
// into the wildcard, answering `false` for a real ability.
// The tests pin every length, but a production build that
// never runs them would ship that silently; these const
// asserts make the same rename fail at compile time in every
// build, at zero runtime cost (standalone `rustc -O` harness:
// the outlined table body is instruction-identical with and
// without them, and a wrong length is a compile error).
// Order mirrors the dispatch groups below.
const _: () = {
    assert!(SHEARS_CARVE.len() == 12);
    assert!(SHOVEL_DOUSE.len() == 12);
    assert!(FIRESTARTER_LIGHT.len() == 17);
    assert!(BRUSH_BRUSH.len() == 11);
    assert!(SHEARS_TRIM.len() == 11);
    assert!(SWORD_SWEEP.len() == 11);
    assert!(TRIDENT_THROW.len() == 13);
    assert!(SHEARS_DISARM.len() == 13);
    assert!(SHEARS_HARVEST.len() == 14);
    assert!(SPYGLASS_SCOPE.len() == 14);
    assert!(FISHING_ROD_CAST.len() == 16);
    assert!(SHEARS_DIG.len() == 10);
    assert!(SHEARS_REMOVE_ARMOR.len() == 19);
};

/// Vanilla's complete default set. Ability names are plain and case-sensitive.
/// Item names answer in every canonical spelling (see
/// `is_shears` and the pattern arms), so the literal
/// branches agree with the tag
/// branches instead of rejecting the bare Bedrock spelling the tag
/// source accepts. Uses resolved tag membership and borrowed strings.
/// The literal and unknown branches never consult `tags` and allocate
/// nothing; the two tag branches delegate to `LootTags::contains`,
/// whose cost (including any allocation) is the tag source's, not
/// this table's.
///
/// `#[inline]`: the live Bedrock caller (`item_can_perform`) queries
/// this on every item-on-block / air-use / entity-interact
/// classification across the crate boundary, so the literal branches
/// must collapse to the string compares at those sites, not a call.
///
/// `#[must_use]`: every caller is an action gate; a discarded verdict
/// would silently ungate the action, so dropping it must not compile
/// clean. Horizon's table has no `shield_block`/`axe_strip` row
/// (blocking is the `blocks_attacks` component's, stripping is the
/// axe-use arm's), so those names answer `false` here like any other
/// unknown ability and must not be added as a second owner.
///
/// Generic over the tag source so the in-crate loot path
/// (`Items::vanilla_can_perform` below, the `stock_condition`
/// caller) monomorphises on the concrete `Items` and its two tag
/// rows call `contains` directly instead of through the vtable;
/// the public `vanilla_can_perform` wrapper below keeps the
/// `&dyn LootTags` signature the root crate's fn-pointer install
/// (`src/server.rs`) and `item_can_perform` already pass, so no
/// caller changes. Standalone `rustc -O` harness of this shape
/// (two tag rows): concrete 53 instructions, no calls; `dyn`
/// 77 instructions plus the indirect vtable call.
#[inline]
#[must_use]
fn vanilla_can_perform_inner<T: LootTags + ?Sized>(item: &str, ability: &str, tags: &T) -> bool {
    // Dispatch is by ability length first, live-query frequency
    // inside each length group (`ALL` keeps Horizon's declaration
    // order): the patterns are disjoint, so grouping cannot change
    // a verdict, but the previous flat `&str` match compared
    // sequentially, so every late arm paid a failed compare
    // against each earlier ability -- `brush_brush`, asked on
    // every item-on-block classification, first compared against
    // all six shears names and `firestarter_light`; `shovel_douse`
    // (the item-on-block fallthrough) against eight names; the
    // air-use arms against nine to twelve; and an unknown ability
    // (loot JSON can name anything) against all thirteen. Length
    // groups cut that to the length jump plus at most the other
    // names sharing the length, live alternatives first inside
    // the group (carve before douse, brush before the loot-only
    // trim/sweep pair, trident before disarm, harvest before
    // spyglass). The four unique lengths (10/16/17/19) still
    // compare the full name in the guard, so length alone never
    // grants an ability. Group lengths are literals -- a pattern
    // cannot spell `SHEARS_DIG.len()` -- and the const asserts
    // above (plus the tests) pin every constant's length to its
    // group, so a rename that changes a length fails at compile
    // time instead of silently ungrouping the arm.
    match ability.len() {
        12 => match ability {
            SHEARS_CARVE => is_shears(item),
            SHOVEL_DOUSE => tags.contains(ITEM_REGISTRY, DOUSES_CAMPFIRES_TAG, item),
            _ => false,
        },
        // The six spellings as patterns, like the
        // single-ability arms below, not a candidate strip
        // and not two `is_vanilla_item` checks: the compiler
        // length-dispatches fixed-length patterns, so every
        // other item -- `minecraft:stick`/`minecraft:brush`
        // (15, the bare flint length) and `minecraft:shears`
        // (16, the `:flint_and_steel` length), asked here on
        // every item-on-block classification -- reaches at
        // most the one fixed-length compare that could match.
        // The two-check form this replaces
        // (`is_vanilla_item(flint) ||
        // is_vanilla_item(fire_charge)`) let the compiler
        // merge the prefixed arms of both checks into one
        // dynamic-length suffix compare, so the canonical
        // and empty-namespace spellings -- the true
        // firestarters and canonical length collisions like
        // `minecraft:diamond_axe` (21) -- paid a `bcmp` call
        // where every other branch of this table compares
        // inline. A hand-written `match item.len()` over the
        // six spelling lengths (25/21/16/15/12/11) compiled
        // to the identical standalone `rustc -O` body as
        // these patterns (43 instructions / 7 branches, no
        // `bcmp` either way), so the patterns keep that
        // codegen without six length literals a rename of
        // either item constant could silently drift from
        // the spellings they gate. The bare spellings read
        // the item constants and the prefixed spellings
        // spell the prefix out; they cannot drift silently,
        // because the corpus tests pin this gate against
        // `item_path_candidate` over `FLINT_AND_STEEL_ITEM` /
        // `FIRE_CHARGE_ITEM` and against `firestarter_consumed`
        // spelling by spelling.
        17 if ability == FIRESTARTER_LIGHT => matches!(
            item,
            FLINT_AND_STEEL_ITEM
                | ":flint_and_steel"
                | "minecraft:flint_and_steel"
                | FIRE_CHARGE_ITEM
                | ":fire_charge"
                | "minecraft:fire_charge"
        ),
        // The single-ability literal arms below (brush here,
        // trident, spyglass, fishing rod) match the item's
        // three spellings as patterns -- bare spelling read
        // from the item constant, prefixed spellings literal,
        // pinned by the corpus tests like the firestarter arm
        // above -- instead of calling a generic helper: the
        // compiler length-dispatches fixed-length patterns, so
        // a query pays one length jump plus the one spelling
        // compare that could match, where the generic helper
        // paid its length-difference dispatch plus a two-piece
        // prefixed compare (and, shared by five item constants,
        // was outlined as one generic body in standalone asm).
        // Shears, shared by six arms, uses the same pattern
        // form through the dedicated `is_shears` wrapper, so
        // the six arms keep one owner.
        11 => match ability {
            BRUSH_BRUSH => matches!(item, BRUSH_ITEM | ":brush" | "minecraft:brush"),
            SHEARS_TRIM => is_shears(item),
            SWORD_SWEEP => tags.contains(ITEM_REGISTRY, SWORDS_TAG, item),
            _ => false,
        },
        13 => match ability {
            TRIDENT_THROW => matches!(item, TRIDENT_ITEM | ":trident" | "minecraft:trident"),
            SHEARS_DISARM => is_shears(item),
            _ => false,
        },
        14 => match ability {
            SHEARS_HARVEST => is_shears(item),
            SPYGLASS_SCOPE => matches!(item, SPYGLASS_ITEM | ":spyglass" | "minecraft:spyglass"),
            _ => false,
        },
        16 if ability == FISHING_ROD_CAST => {
            matches!(item, FISHING_ROD_ITEM | ":fishing_rod" | "minecraft:fishing_rod")
        }
        10 if ability == SHEARS_DIG => is_shears(item),
        19 if ability == SHEARS_REMOVE_ARMOR => is_shears(item),
        _ => false,
    }
}

/// The table over a type-erased tag source: the signature the
/// root crate installs as a fn pointer and `item_can_perform`
/// passes its catalog-or-empty choice through. One owner with
/// the concrete loot path -- both answer from
/// `vanilla_can_perform_inner`, so the two cannot drift.
#[inline]
#[must_use]
pub fn vanilla_can_perform(item: &str, ability: &str, tags: &dyn LootTags) -> bool {
    vanilla_can_perform_inner(item, ability, tags)
}

/// Whether using this firestarter spends the item itself: the
/// fire charge is consumed, flint and steel takes durability
/// instead. Horizon's table groups both under
/// `firestarter_light`; this is the one owner of the
/// consume-vs-damage split (the sound-name/pitch restatements
/// named in the module header do not decide the split)
/// between them, so the live arms that gate on that ability
/// (item-on-block and dispenser classification in
/// `src/items.rs`, TNT priming in `src/server.rs`, creeper
/// ignition in `src/entities.rs`) ask here instead of each
/// restating the fire charge's name. That restatement had
/// already drifted: the classification arms compared the
/// short name while the TNT/creeper arms compared the exact
/// `minecraft:fire_charge`, so a held stack carrying the
/// bare or empty-namespace spelling the ability gate accepts
/// primed the TNT/creeper but took durability damage instead
/// of being consumed. Answers in the same spellings as the
/// table: a foreign-namespace `example:fire_charge` is not
/// the vanilla item and is not consumed here (it never
/// passes the gate either). The three spellings as
/// patterns, like the `firestarter_light` arm and
/// `is_shears`, not the generic helper form: that compared
/// a prefixed spelling in two pieces (suffix then prefix,
/// marker then suffix), while the compiler
/// length-dispatches these patterns to one fixed-length
/// compare (standalone `rustc -O` asm of the outlined
/// body: 37 instructions / 5 branches through the helper,
/// 31 / 3 as patterns -- identical to the hand-written
/// `match item.len()` this replaced, without its three
/// length literals to drift from the spellings). The bare
/// spelling reads the item constant and the prefixed
/// spellings spell the prefix out, pinned against the
/// gate spelling by spelling by the corpus tests, so the
/// split cannot drift from `firestarter_light`.
#[inline]
#[must_use]
pub fn firestarter_consumed(item: &str) -> bool {
    matches!(
        item,
        FIRE_CHARGE_ITEM | ":fire_charge" | "minecraft:fire_charge"
    )
}

impl Items {
    /// The item-layer default, read against this catalog's own tag
    /// sets. This is the sole default owner: no `can_perform_action`
    /// override layer exists in the Bedrock tree, so loot and live
    /// action sites both answer from this one table.
    #[inline]
    #[must_use]
    pub(crate) fn vanilla_can_perform(&self, item: &str, ability: &str) -> bool {
        // Concrete `self`, not `&dyn`: the loot path's tag rows
        // call `Items::contains` directly (see the inner fn).
        vanilla_can_perform_inner(item, ability, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// Tag source whose members are deliberately not vanilla item names, so a
    /// pass can only come from resolved tag membership, never from the item
    /// name. Answers only the exact `(registry, tag)` pairs the table must
    /// query; any other pair is empty.
    struct FakeTags;

    impl LootTags for FakeTags {
        fn members(&self, registry: &str, tag: &str) -> Vec<String> {
            match (registry, tag) {
                ("item", "minecraft:swords") => vec!["example:training_sword".to_owned()],
                ("item", "minecraft:douses_campfires") => vec!["example:wet_mop".to_owned()],
                _ => Vec::new(),
            }
        }
    }

    struct NoTags;

    impl LootTags for NoTags {
        fn members(&self, _registry: &str, _tag: &str) -> Vec<String> {
            Vec::new()
        }
    }

    /// Every ability in the table with an item that must pass it: thirteen
    /// distinct abilities over fourteen rows, because `firestarter_light`
    /// has two literal items. The two tag abilities use `FakeTags` members;
    /// the rest are literal items.
    const ALL_ROWS: [(&str, &str); 14] = [
        ("example:training_sword", "sword_sweep"),
        ("example:wet_mop", "shovel_douse"),
        ("minecraft:shears", "shears_dig"),
        ("minecraft:shears", "shears_harvest"),
        ("minecraft:shears", "shears_remove_armor"),
        ("minecraft:shears", "shears_carve"),
        ("minecraft:shears", "shears_disarm"),
        ("minecraft:shears", "shears_trim"),
        ("minecraft:fishing_rod", "fishing_rod_cast"),
        ("minecraft:trident", "trident_throw"),
        ("minecraft:brush", "brush_brush"),
        ("minecraft:flint_and_steel", "firestarter_light"),
        ("minecraft:spyglass", "spyglass_scope"),
        ("minecraft:fire_charge", "firestarter_light"),
    ];

    #[test]
    fn every_ability_accepts_its_vanilla_item() {
        for (item, ability) in ALL_ROWS {
            assert!(
                vanilla_can_perform(item, ability, &FakeTags),
                "{item} must perform {ability}"
            );
        }
        // Fourteen rows, thirteen distinct ability names (firestarter twice).
        let mut abilities: Vec<&str> = ALL_ROWS.iter().map(|&(_, a)| a).collect();
        abilities.sort_unstable();
        abilities.dedup();
        assert_eq!(abilities.len(), 13);
    }

    #[test]
    fn all_lists_exactly_the_table_abilities() {
        // ALL (constants) and ALL_ROWS (literals) must name the same
        // thirteen abilities: a constant added without a match arm,
        // or an arm without a constant, fails here. The literal rows
        // also pin each constant's spelling, since the match keys on
        // the constants while the rows query by literal.
        let mut from_rows: Vec<&str> = ALL_ROWS.iter().map(|&(_, a)| a).collect();
        from_rows.sort_unstable();
        from_rows.dedup();
        let mut from_all: Vec<&str> = ALL.to_vec();
        from_all.sort_unstable();
        assert_eq!(from_all, from_rows);
        assert_eq!(ALL.len(), 13);
    }

    #[test]
    fn tag_branches_follow_membership_not_the_item_name() {
        // A vanilla-looking name that is not a tag member fails...
        assert!(!vanilla_can_perform(
            "minecraft:diamond_sword",
            "sword_sweep",
            &FakeTags
        ));
        assert!(!vanilla_can_perform(
            "minecraft:diamond_shovel",
            "shovel_douse",
            &FakeTags
        ));
        // ...a member of one tag does not leak into the other ability...
        assert!(!vanilla_can_perform(
            "example:training_sword",
            "shovel_douse",
            &FakeTags
        ));
        assert!(!vanilla_can_perform(
            "example:wet_mop",
            "sword_sweep",
            &FakeTags
        ));
        // ...and with no tags bound at all, both tag abilities are false
        // even for the canonical vanilla items.
        assert!(!vanilla_can_perform(
            "minecraft:diamond_sword",
            "sword_sweep",
            &NoTags
        ));
        assert!(!vanilla_can_perform(
            "minecraft:diamond_shovel",
            "shovel_douse",
            &NoTags
        ));
        // Literal branches do not consult tags: they pass with none bound.
        assert!(vanilla_can_perform(
            "minecraft:shears",
            "shears_dig",
            &NoTags
        ));
        assert!(vanilla_can_perform(
            "minecraft:brush",
            "brush_brush",
            &NoTags
        ));
    }

    #[test]
    fn every_ability_rejects_an_unrelated_item() {
        for (_, ability) in ALL_ROWS {
            assert!(
                !vanilla_can_perform("minecraft:stick", ability, &FakeTags),
                "stick must not perform {ability}"
            );
        }
        // Cross-checks between literal branches: holding one tool does not
        // grant another tool's ability.
        for (item, ability) in [
            ("minecraft:shears", "brush_brush"),
            ("minecraft:brush", "shears_carve"),
            ("minecraft:trident", "fishing_rod_cast"),
            ("minecraft:fishing_rod", "trident_throw"),
            ("minecraft:spyglass", "firestarter_light"),
            ("minecraft:flint_and_steel", "spyglass_scope"),
            ("minecraft:fire_charge", "shears_trim"),
        ] {
            assert!(
                !vanilla_can_perform(item, ability, &FakeTags),
                "{item} must not perform {ability}"
            );
        }
    }

    #[test]
    fn names_are_exact_and_case_sensitive() {
        for (item, ability) in [
            // Miscased / padded / foreign-namespace item names are not
            // the literal item. (Bare and empty-namespace spellings are:
            // they canonicalise to it, pinned positively below.)
            ("minecraft:Shears", "shears_dig"),
            ("Shears", "shears_dig"),
            ("minecraft:shears ", "shears_dig"),
            (" shears", "shears_dig"),
            ("example:shears", "shears_dig"),
            // Namespace case/charset is exact too: only the
            // canonical, bare and empty-namespace spellings name
            // the item, and a path segment is a different item,
            // not shears.
            ("Minecraft:shears", "shears_dig"),
            ("mine craft:shears", "shears_dig"),
            ("minecraft:tools/shears", "shears_dig"),
            ("minecraft:example:shears", "shears_dig"),
            ("", "shears_dig"),
            (":", "shears_dig"),
            ("minecraft:", "shears_dig"),
            ("example:brush", "brush_brush"),
            ("minecraft:BRUSH", "brush_brush"),
            // Ability names are plain: no namespace, no case folding, no trim.
            ("minecraft:shears", "minecraft:shears_dig"),
            ("minecraft:shears", "SHEARS_DIG"),
            ("minecraft:shears", "shears_dig "),
            ("minecraft:shears", ""),
            ("example:training_sword", "minecraft:sword_sweep"),
            ("example:training_sword", "Sword_Sweep"),
            // Unknown abilities never pass, whatever is held. In
            // particular Horizon's table has no shield_block /
            // axe_strip row: even the canonical item for those
            // actions answers false here (blocks_attacks component
            // and the axe-use arm own them, not this table).
            ("minecraft:shears", "shield_block"),
            ("minecraft:shield", "shield_block"),
            ("minecraft:diamond_axe", "axe_strip"),
            ("example:training_sword", "unknown_ability"),
        ] {
            assert!(
                !vanilla_can_perform(item, ability, &FakeTags),
                "{item:?} must not perform {ability:?}"
            );
        }
    }

    #[test]
    fn literal_branches_accept_every_canonical_spelling() {
        // The Bedrock boundary produces bare and empty-namespace item
        // names, and the tag branches already answer for them (the tag
        // source canonicalises the queried id): a bare diamond sword
        // sweeps. The literal branches must agree, not reject the same
        // spelling — every literal row passes in all three spellings,
        // still without consulting tags.
        for (item, ability) in ALL_ROWS {
            let Some(path) = item.strip_prefix("minecraft:") else {
                continue; // the two tag rows, covered via Items below
            };
            for spelling in [item.to_owned(), path.to_owned(), format!(":{path}")] {
                assert!(
                    vanilla_can_perform(&spelling, ability, &PanicTags),
                    "{spelling} must perform {ability}"
                );
            }
        }
        // Cross-branch agreement through the production tag source: the
        // bare spelling that passes the tag branch passes the literal
        // branch too, and a foreign namespace passes neither.
        let items = Items::for_tests(HashMap::new());
        assert!(items.vanilla_can_perform("diamond_sword", "sword_sweep"));
        assert!(items.vanilla_can_perform("shears", "shears_dig"));
        assert!(items.vanilla_can_perform(":shears", "shears_harvest"));
        assert!(items.vanilla_can_perform("fire_charge", "firestarter_light"));
        assert!(!items.vanilla_can_perform("example:shears", "shears_dig"));
        assert!(!items.vanilla_can_perform("example:diamond_sword", "sword_sweep"));
    }

    /// Tag source that must never be consulted: any query panics. Pins the
    /// documented contract that literal/unknown branches short-circuit
    /// before touching `tags` (the live Bedrock caller queries shears,
    /// firestarter and brush on every item-on-block classification, so a
    /// tag read there would be pure overhead on the hot path).
    struct PanicTags;

    impl LootTags for PanicTags {
        fn members(&self, registry: &str, tag: &str) -> Vec<String> {
            panic!("literal/unknown branches must not query tags ({registry}, {tag})")
        }
        fn contains(&self, registry: &str, tag: &str, _id: &str) -> bool {
            panic!("literal/unknown branches must not query tags ({registry}, {tag})")
        }
    }

    #[test]
    fn literal_and_unknown_branches_never_consult_tags() {
        for (item, ability) in ALL_ROWS {
            if matches!(ability, "sword_sweep" | "shovel_douse") {
                continue;
            }
            assert!(vanilla_can_perform(item, ability, &PanicTags), "{item}: {ability}");
            assert!(!vanilla_can_perform("minecraft:stick", ability, &PanicTags));
        }
        assert!(!vanilla_can_perform("minecraft:shears", "unknown_ability", &PanicTags));
        assert!(!vanilla_can_perform("minecraft:shears", "", &PanicTags));
    }

    #[test]
    fn no_item_performs_an_ability_outside_its_rows() {
        // Exhaustive cross-matrix, not spot checks: every distinct item in
        // the table against every distinct ability, positive exactly on
        // its ALL_ROWS pairs. Catches a literal item leaking into a
        // neighbouring branch (e.g. brush joining the shears group) even
        // where no hand-picked cross-check names that pair.
        let mut items: Vec<&str> = ALL_ROWS.iter().map(|&(i, _)| i).collect();
        items.sort_unstable();
        items.dedup();
        let mut abilities: Vec<&str> = ALL_ROWS.iter().map(|&(_, a)| a).collect();
        abilities.sort_unstable();
        abilities.dedup();
        for item in items {
            for &ability in &abilities {
                assert_eq!(
                    vanilla_can_perform(item, ability, &FakeTags),
                    ALL_ROWS.contains(&(item, ability)),
                    "{item} x {ability}"
                );
            }
        }
    }

    /// Tag source answering only through `contains`; `members` panics.
    /// Production `Items` overrides `contains` allocation-free while its
    /// `members` clones and sorts, and the loot caller asks per condition
    /// of every roll — so the tag branches must delegate to `contains`,
    /// never materialise `members`. (`FakeTags` above pins the opposite
    /// source shape: members-only, via the trait's default `contains`.
    /// No production source answers that way any more — the Bedrock
    /// catalog is `Items` itself, whose `LootTags` impl in
    /// `loot_tags.rs` overrides `contains`, as does the world loot
    /// engine's `LootData`; the old members-only Bedrock tag source in
    /// `src/items.rs` is deleted. `FakeTags` stays as the trait-default
    /// shape a third-party source could still present.)
    struct ContainsOnlyTags;

    impl LootTags for ContainsOnlyTags {
        fn members(&self, registry: &str, tag: &str) -> Vec<String> {
            panic!("tag branches must use contains, not members ({registry}, {tag})")
        }
        fn contains(&self, registry: &str, tag: &str, id: &str) -> bool {
            matches!(
                (registry, tag, id),
                ("item", "minecraft:swords", "example:training_sword")
                    | ("item", "minecraft:douses_campfires", "example:wet_mop")
            )
        }
    }

    #[test]
    fn tag_branches_delegate_to_contains_not_members() {
        assert!(vanilla_can_perform(
            "example:training_sword",
            "sword_sweep",
            &ContainsOnlyTags
        ));
        assert!(vanilla_can_perform(
            "example:wet_mop",
            "shovel_douse",
            &ContainsOnlyTags
        ));
        // Exact (registry, tag, id) triples only: no cross-tag leak, and a
        // canonical vanilla name the source does not claim still fails.
        assert!(!vanilla_can_perform(
            "example:training_sword",
            "shovel_douse",
            &ContainsOnlyTags
        ));
        assert!(!vanilla_can_perform(
            "minecraft:diamond_sword",
            "sword_sweep",
            &ContainsOnlyTags
        ));
    }

    #[test]
    fn items_method_delegates_with_its_own_tag_sets() {
        let items = Items::for_tests(HashMap::from([
            (
                "minecraft:swords".to_owned(),
                HashSet::from(["minecraft:diamond_sword".to_owned()]),
            ),
            (
                "minecraft:douses_campfires".to_owned(),
                HashSet::from(["minecraft:diamond_shovel".to_owned()]),
            ),
        ]));
        assert!(items.vanilla_can_perform("minecraft:diamond_sword", "sword_sweep"));
        assert!(items.vanilla_can_perform("minecraft:diamond_shovel", "shovel_douse"));
        assert!(!items.vanilla_can_perform("minecraft:diamond_axe", "sword_sweep"));
        assert!(!items.vanilla_can_perform("minecraft:diamond_sword", "shovel_douse"));
        // Literal branches pass through the method without any tag entry.
        assert!(items.vanilla_can_perform("minecraft:shears", "shears_harvest"));
        assert!(items.vanilla_can_perform("minecraft:fire_charge", "firestarter_light"));
        assert!(!items.vanilla_can_perform("minecraft:shears", "unknown_ability"));
    }

    #[test]
    fn concrete_and_dyn_tag_paths_agree_on_every_row() {
        // Regression for the generic-inner split: the loot path
        // (`Items` method, concrete `self`) and the public
        // `&dyn LootTags` wrapper the root crate installs must
        // answer identically on every row -- tag rows included,
        // where the concrete path now calls `contains` directly
        // instead of through the vtable. A loaded tag set (not
        // only the empty-catalog fallback) is used so the tag
        // verdicts come from the catalog both paths share.
        let items = Items::for_tests(HashMap::from([
            (
                "minecraft:swords".to_owned(),
                HashSet::from(["minecraft:diamond_sword".to_owned()]),
            ),
            (
                "minecraft:douses_campfires".to_owned(),
                HashSet::from(["minecraft:diamond_shovel".to_owned()]),
            ),
        ]));
        let dyn_tags: &dyn LootTags = &items;
        for ability in ALL {
            for item in [
                "minecraft:shears",
                "shears",
                ":shears",
                "example:shears",
                "minecraft:diamond_sword",
                "minecraft:diamond_shovel",
                "minecraft:fire_charge",
                "minecraft:brush",
                "minecraft:trident",
                "minecraft:spyglass",
                "minecraft:fishing_rod",
                "minecraft:stick",
            ] {
                assert_eq!(
                    items.vanilla_can_perform(item, ability),
                    vanilla_can_perform(item, ability, dyn_tags),
                    "{item} {ability}: concrete and dyn paths split"
                );
            }
        }
        // The tag rows really do pass through the loaded sets on
        // both paths, so the agreement above is not two falses.
        assert!(items.vanilla_can_perform("minecraft:diamond_sword", "sword_sweep"));
        assert!(vanilla_can_perform(
            "minecraft:diamond_shovel",
            "shovel_douse",
            dyn_tags
        ));
    }

    #[test]
    fn tag_branches_agree_with_literal_spellings_through_production_items() {
        // Through the production tag source (`Items`, whose `contains`
        // `loot_tags.rs` overrides — see `ContainsOnlyTags`), both tag
        // abilities answer in exactly the literal branches' three
        // spellings: canonical, bare and empty-namespace pass (the
        // empty catalog answers from the Bedrock ability-tag fallback),
        // while a foreign namespace or miscasing fails, so the two
        // branch kinds of this one table cannot split on spelling.
        // The empty-namespace `shovel_douse` spelling is the live
        // item-on-block query; it was pinned nowhere in this file.
        let items = Items::for_tests(HashMap::new());
        for (path, ability) in [
            ("diamond_sword", "sword_sweep"),
            ("iron_shovel", "shovel_douse"),
        ] {
            for spelling in [
                format!("minecraft:{path}"),
                path.to_owned(),
                format!(":{path}"),
            ] {
                assert!(
                    items.vanilla_can_perform(&spelling, ability),
                    "{spelling} must perform {ability}"
                );
            }
            for spelling in [
                format!("example:{path}"),
                format!("Minecraft:{path}"),
                format!("minecraft:{path} "),
                format!(" {path}"),
                format!("#{path}"),
                format!("#minecraft:{path}"),
                format!("::{path}"),
                format!("minecraft::{path}"),
                format!("minecraft:tools/{path}"),
                format!("minecraft:{path}:0"),
            ] {
                assert!(
                    !items.vanilla_can_perform(&spelling, ability),
                    "{spelling:?} must not perform {ability}"
                );
            }
        }
    }

    #[test]
    fn firestarter_consumed_splits_the_two_firestarters_in_every_spelling() {
        // The consume-vs-damage split must agree with the gate:
        // every spelling `firestarter_light` accepts for the
        // fire charge is consumed, and every spelling it
        // accepts for flint and steel is not. (The TNT/creeper
        // arms previously compared the exact canonical name,
        // so a bare `fire_charge` stack was damaged, not spent.)
        for spelling in ["minecraft:fire_charge", "fire_charge", ":fire_charge"] {
            assert!(vanilla_can_perform(spelling, FIRESTARTER_LIGHT, &PanicTags));
            assert!(firestarter_consumed(spelling), "{spelling} is spent");
        }
        for spelling in [
            "minecraft:flint_and_steel",
            "flint_and_steel",
            ":flint_and_steel",
        ] {
            assert!(vanilla_can_perform(spelling, FIRESTARTER_LIGHT, &PanicTags));
            assert!(!firestarter_consumed(spelling), "{spelling} takes damage");
        }
        // The fall-through items `item_on_block` classifies after
        // the firestarter query never pass its gate, bare spelling
        // included: the arm reads the one parsed path against both
        // firestarters, it does not widen to neighbouring tools.
        for item in ["brush", ":brush", "minecraft:brush", "shears", "iron_shovel"] {
            assert!(
                !vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags),
                "{item} must not perform firestarter_light"
            );
        }
        // Nothing else is consumed by this split: a foreign
        // namespace is a different item (and fails the gate),
        // and unrelated or miscased names stay false.
        for item in [
            "example:fire_charge",
            "Minecraft:fire_charge",
            "minecraft:example:fire_charge",
            "minecraft:Fire_Charge",
            "fire_charge ",
            "minecraft:shears",
            "",
        ] {
            assert!(!firestarter_consumed(item), "{item:?} is not spent");
        }
    }

    /// Tag source recording the exact id it was queried with.
    struct RecordingTags(std::cell::RefCell<Vec<(String, String, String)>>);

    impl LootTags for RecordingTags {
        fn members(&self, _registry: &str, _tag: &str) -> Vec<String> {
            Vec::new()
        }
        fn contains(&self, registry: &str, tag: &str, id: &str) -> bool {
            self.0
                .borrow_mut()
                .push((registry.to_owned(), tag.to_owned(), id.to_owned()));
            false
        }
    }

    #[test]
    fn tag_branches_pass_the_item_through_unrewritten() {
        // Canonicalisation is the tag source's job (both
        // production sources do it); this table must not
        // rewrite the item first. Rebuilding
        // `minecraft:{short_name}` here would erase a foreign
        // namespace into the vanilla item before the tag
        // check -- the exact regression `item_can_perform`
        // was fixed for on the literal branches -- so the id
        // reaching `contains` is byte-for-byte the caller's,
        // bare, empty-namespace and foreign spellings alike.
        let tags = RecordingTags(std::cell::RefCell::new(Vec::new()));
        for item in ["diamond_sword", ":diamond_sword", "example:diamond_sword"] {
            assert!(!vanilla_can_perform(item, SWORD_SWEEP, &tags));
        }
        assert!(!vanilla_can_perform("iron_shovel", SHOVEL_DOUSE, &tags));
        assert_eq!(
            *tags.0.borrow(),
            vec![
                ("item".into(), "minecraft:swords".into(), "diamond_sword".into()),
                ("item".into(), "minecraft:swords".into(), ":diamond_sword".into()),
                (
                    "item".into(),
                    "minecraft:swords".into(),
                    "example:diamond_sword".into()
                ),
                (
                    "item".into(),
                    "minecraft:douses_campfires".into(),
                    "iron_shovel".into()
                ),
            ]
        );
    }

    #[test]
    fn tag_syntax_and_doubled_colons_are_not_item_spellings() {
        // `#` is tag-query syntax, not part of an item id, and
        // a doubled colon is not the empty namespace: neither
        // may be normalised into the vanilla item here (the
        // tag branches' sources canonicalise member ids, but
        // a `#`-prefixed tool is not a member spelling).
        for item in [
            "#minecraft:shears",
            "#shears",
            "::shears",
            "minecraft::shears",
            "minecraft:shears:0",
        ] {
            assert!(
                !vanilla_can_perform(item, SHEARS_DIG, &PanicTags),
                "{item:?} is not shears"
            );
        }
        for item in ["#minecraft:fire_charge", "::fire_charge", "minecraft::fire_charge"] {
            assert!(!firestarter_consumed(item), "{item:?} is not spent");
            assert!(!vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags));
        }
        // ALL keeps Horizon's declaration order, not the match
        // length groups' live-frequency order: the two orders are
        // deliberately different and neither may drift into
        // the other unnoticed.
        assert_eq!(
            ALL,
            [
                "sword_sweep",
                "shovel_douse",
                "shears_dig",
                "shears_harvest",
                "shears_remove_armor",
                "shears_carve",
                "shears_disarm",
                "shears_trim",
                "fishing_rod_cast",
                "trident_throw",
                "brush_brush",
                "firestarter_light",
                "spyglass_scope",
            ]
        );
    }

    #[test]
    fn literal_identity_agrees_with_identifier_canonicalisation() {
        // The literal branches answer by exact three-spelling
        // identity (see `item_path_candidate`), the tag branches
        // by `Identifier` canonicalisation in the tag source.
        // Over a corpus of spellings and near misses, the two
        // must name the same item: a spelling-rule change in
        // `Identifier` (e.g. accepting a miscased namespace)
        // fails here instead of silently splitting this table's
        // literal and tag branches.
        for (item, ability) in ALL_ROWS {
            let Some(path) = item.strip_prefix("minecraft:") else {
                continue; // the two tag rows
            };
            for spelling in [
                item.to_owned(),
                path.to_owned(),
                format!(":{path}"),
                format!("example:{path}"),
                format!("Minecraft:{path}"),
                format!("minecraft:tools/{path}"),
                format!("minecraft:.{path}"),
                format!("minecraft:{path}."),
                format!("minecraft:{path}/"),
                format!("::{path}"),
                format!("minecraft::{path}"),
                format!("#{item}"),
                format!("{item} "),
                format!(" {item}"),
                format!("minecraft:example:{path}"),
            ] {
                let canonical =
                    horizon_core::identifier::Identifier::try_parse(&spelling)
                        .map(|id| id.to_string());
                assert_eq!(
                    vanilla_can_perform(&spelling, ability, &PanicTags),
                    canonical.as_deref() == Some(item),
                    "{spelling:?} x {ability}"
                );
            }
        }
    }

    #[test]
    fn every_spelling_cross_matrix_matches_the_canonical_matrix() {
        // The cross-matrix above pins canonical items x abilities and
        // the spelling test pins each row's positives in all three
        // spellings, but neither pins that a bare/empty-namespace
        // spelling stays out of *neighbouring* abilities: a
        // regression letting `:brush` also satisfy the shears group
        // (while still brushing), or bare `fire_charge` also scope
        // like a spyglass, would pass both. Every literal item in every spelling
        // against every ability must give exactly its canonical
        // verdict.
        let mut abilities: Vec<&str> = ALL_ROWS.iter().map(|&(_, a)| a).collect();
        abilities.sort_unstable();
        abilities.dedup();
        for (item, _) in ALL_ROWS {
            let Some(path) = item.strip_prefix("minecraft:") else {
                continue; // the two tag rows, covered through Items below
            };
            for spelling in [item.to_owned(), path.to_owned(), format!(":{path}")] {
                for &ability in &abilities {
                    assert_eq!(
                        vanilla_can_perform(&spelling, ability, &FakeTags),
                        ALL_ROWS.contains(&(item, ability)),
                        "{spelling} x {ability}"
                    );
                }
            }
        }
        // The tag rows through the production tag source, same
        // exhaustive shape: each spelling of a sword/shovel performs
        // exactly its own tag ability and no literal one, so the tag
        // and literal branches cannot split on spelling anywhere in
        // the matrix, not only on the diagonal.
        let items = Items::for_tests(HashMap::new());
        for (path, own) in [
            ("diamond_sword", "sword_sweep"),
            ("iron_shovel", "shovel_douse"),
        ] {
            for spelling in [
                format!("minecraft:{path}"),
                path.to_owned(),
                format!(":{path}"),
            ] {
                for &ability in &abilities {
                    assert_eq!(
                        items.vanilla_can_perform(&spelling, ability),
                        ability == own,
                        "{spelling} x {ability}"
                    );
                }
            }
        }
        // Gate/consumed agreement over the near-miss corpus, as one
        // truth table: `firestarter_consumed` is true exactly for
        // the fire-charge spellings that pass `firestarter_light`,
        // never for a flint spelling and never for a spelling the
        // gate rejects (a consumed-but-ungated item would be spent
        // by an arm that never classified it as a firestarter).
        for (spelling, gate, consumed) in [
            ("minecraft:fire_charge", true, true),
            ("fire_charge", true, true),
            (":fire_charge", true, true),
            ("minecraft:flint_and_steel", true, false),
            ("flint_and_steel", true, false),
            (":flint_and_steel", true, false),
            ("example:fire_charge", false, false),
            ("example:flint_and_steel", false, false),
            ("Minecraft:fire_charge", false, false),
            ("minecraft:Fire_Charge", false, false),
            ("minecraft:fire_charge ", false, false),
            (" fire_charge", false, false),
            ("::fire_charge", false, false),
            ("minecraft::fire_charge", false, false),
            ("#minecraft:fire_charge", false, false),
            ("minecraft:tools/fire_charge", false, false),
            ("minecraft:fire_charge:0", false, false),
            ("", false, false),
            (":", false, false),
            ("minecraft:", false, false),
        ] {
            assert_eq!(
                vanilla_can_perform(spelling, FIRESTARTER_LIGHT, &PanicTags),
                gate,
                "{spelling:?} gate"
            );
            assert_eq!(firestarter_consumed(spelling), consumed, "{spelling:?} consumed");
            assert!(!consumed || gate, "{spelling:?} consumed implies gated");
        }
    }

    #[test]
    fn length_gate_agrees_with_candidate_identity() {
        // `is_vanilla_item` (length-gated reference), the
        // production `is_shears` pattern wrapper and the
        // firestarter arm's spelling patterns must answer exactly
        // what the plain candidate identity answers, for
        // every literal item:
        // spellings, same-length collisions (the only inputs
        // that reach a byte compare past the gate), off-by-one
        // lengths, and unrelated canonical items whose length
        // matches no spelling (the hot-path rejects). A gate
        // that admitted a collision or dropped a spelling
        // fails here, not at a live action site.
        let reference = |item: &str, path: &str| item_path_candidate(item) == path;
        for path in [
            SHEARS_ITEM,
            FLINT_AND_STEEL_ITEM,
            FIRE_CHARGE_ITEM,
            BRUSH_ITEM,
            SPYGLASS_ITEM,
            TRIDENT_ITEM,
            FISHING_ROD_ITEM,
        ] {
            assert!(!path.contains(':'), "{path} must stay colon-free");
            let mut corpus = vec![
                path.to_owned(),
                format!(":{path}"),
                format!("minecraft:{path}"),
                format!("example:{path}"),
                format!("Minecraft:{path}"),
                format!("{path}x"),
                format!(":{path}x"),
                format!("minecraft:{path}x"),
                format!("minecraft:{}x", &path[..path.len() - 1]),
                format!(":{}x", &path[..path.len() - 1]),
                format!("{}x", &path[..path.len() - 1]),
                format!("minecraft:{path} "),
                String::new(),
                ":".to_owned(),
                "minecraft:".to_owned(),
                "minecraft:stick".to_owned(),
                "minecraft:iron_shovel".to_owned(),
                "minecraft:diamond_sword".to_owned(),
            ];
            // Every prefix truncation: lengths sweeping through
            // and past each spelling length.
            for n in 0..=path.len() {
                corpus.push(path[..n].to_owned());
                corpus.push(format!("minecraft:{}", &path[..n]));
            }
            for item in &corpus {
                assert_eq!(
                    is_vanilla_item(item, path),
                    reference(item, path),
                    "{item:?} vs {path}"
                );
                if path == SHEARS_ITEM {
                    assert_eq!(
                        is_shears(item),
                        reference(item, path),
                        "{item:?} is_shears"
                    );
                }
            }
        }
        // Firestarter gate: same agreement through the public
        // table, collisions included (a 15/16/25-byte item is
        // compared against a flint spelling, an 11/12/21-byte
        // one against a fire-charge spelling, everything else
        // rejected by the pattern length dispatch).
        for item in [
            "fire_charge",
            ":fire_charge",
            "minecraft:fire_charge",
            "flint_and_steel",
            ":flint_and_steel",
            "minecraft:flint_and_steel",
            "fire_chargx",
            ":fire_chargx",
            "minecraft:fire_chargx",
            "flint_and_steex",
            ":flint_and_steex",
            "minecraft:flint_and_steex",
            "minecraft:brush",
            "minecraft:shears",
            "minecraft:iron_shovel",
            "minecraft:stick",
            "example:fire_charge",
            "",
        ] {
            assert_eq!(
                vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags),
                reference(item, FIRE_CHARGE_ITEM) || reference(item, FLINT_AND_STEEL_ITEM),
                "{item:?} firestarter gate"
            );
        }
    }

    #[test]
    fn firestarter_arm_matches_spellings_not_candidate_stripped() {
        // Regression for the firestarter arm's prefix scan: it
        // gated on the six spelling lengths, then still ran
        // `item_path_candidate`, so canonical length collisions
        // asked on every item-on-block classification --
        // `minecraft:stick`/`minecraft:brush` (15 bytes = bare
        // `flint_and_steel`) and `minecraft:shears` (16 =
        // `:flint_and_steel`) -- scanned the whole 10-byte
        // `minecraft:` prefix only to fail. The two-check
        // `is_vanilla_item` form that followed fixed the scan
        // but let the compiler merge both checks' prefixed
        // arms into one dynamic-length suffix compare, so
        // canonical/empty-namespace spellings paid a `bcmp`
        // call (see the arm's comment); the hand-written
        // `match item.len()` after that kept six length
        // literals a constant rename could drift from the
        // spellings. The arm now matches the six spellings as
        // patterns, which the compiler length-dispatches to
        // the identical body. Verdicts cannot observe the
        // scan, the call or the literals, so pin the arm's
        // shape in source (same style as the arm-order test
        // below) plus the collision verdicts.
        assert_eq!(
            [
                FIRE_CHARGE_ITEM.len(),
                FIRE_CHARGE_ITEM.len() + 1,
                FIRE_CHARGE_ITEM.len() + 10,
            ],
            [11, 12, 21]
        );
        assert_eq!(
            [
                FLINT_AND_STEEL_ITEM.len(),
                FLINT_AND_STEEL_ITEM.len() + 1,
                FLINT_AND_STEEL_ITEM.len() + 10,
            ],
            [15, 16, 25]
        );
        let source = include_str!("item_abilities.rs");
        // The header's first occurrence is the arm; its
        // closing `),` ends the slice, so the
        // shape assertions run against the arm, not this
        // test's own strings.
        let arm = source
            .split_once("17 if ability == FIRESTARTER_LIGHT =>")
            .expect("firestarter arm present")
            .1
            .split_once("\n        ),")
            .expect("firestarter arm closes")
            .0;
        assert!(
            arm.contains("matches!("),
            "firestarter arm must match its spellings: {arm}"
        );
        for spelling in [
            "minecraft:flint_and_steel",
            "minecraft:fire_charge",
            ":flint_and_steel",
            ":fire_charge",
        ] {
            assert!(
                arm.contains(&format!("\"{spelling}\"")),
                "firestarter arm must match the fixed-length {spelling} literal: {arm}"
            );
        }
        for constant in ["FLINT_AND_STEEL_ITEM", "FIRE_CHARGE_ITEM"] {
            assert!(
                arm.contains(constant),
                "firestarter arm's bare spelling must read {constant}: {arm}"
            );
        }
        assert!(
            !arm.contains("is_vanilla_item") && !arm.contains("||"),
            "two merged checks reintroduce the dynamic-length bcmp: {arm}"
        );
        assert!(
            !arm.contains("match item.len()"),
            "hand-written length literals can drift from the spellings: {arm}"
        );
        assert!(
            !arm.contains("item_path_candidate"),
            "firestarter arm must not strip prefixes: {arm}"
        );
        // Collision verdicts: every spelling length of both
        // firestarters, held by an unrelated item, is false;
        // the real spellings still pass.
        for item in [
            "minecraft:stick",  // 15, bare-flint length
            "minecraft:brush",  // 15
            "minecraft:shears", // 16, `:flint_and_steel` length
            "flint_and_steex",  // 15
            ":flint_and_steex", // 16
            "minecraft:flint_and_steex", // 25
            "fire_chargx",      // 11
            ":fire_chargx",     // 12
            "minecraft:fire_chargx", // 21
            "minecraft:diamond_axe", // 21, canonical fire-charge length
            ":diamond_axe",     // 12, empty-namespace fire-charge length
        ] {
            assert!(
                !vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags),
                "{item} must not perform firestarter_light"
            );
        }
        for item in [
            "flint_and_steel",
            ":flint_and_steel",
            "minecraft:flint_and_steel",
            "fire_charge",
            ":fire_charge",
            "minecraft:fire_charge",
        ] {
            assert!(
                vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags),
                "{item} must perform firestarter_light"
            );
        }
    }

    #[test]
    fn match_arm_order_follows_live_query_frequency() {
        // The match's documented contract is length-first dispatch
        // with live-query frequency inside each length group (see
        // the comment on the match): the item-on-block sequence
        // shears_carve -> firestarter_light -> brush_brush ->
        // shovel_douse is asked on every block interaction, so
        // those groups/alternatives lead, the air-use arms follow
        // in server query order, and the loot-only sword_sweep
        // sits last in its group. Verdicts cannot observe arm
        // order (the patterns are disjoint), so pin the source
        // order itself, the same way the ALL declaration order is
        // pinned above; the flat sequential match this replaced
        // made brush_brush compare against seven earlier names
        // and shovel_douse against eight on every classification.
        // Exact arm sequence, read off the match lines (comment
        // lines skipped, scan stops at the firestarter_consumed
        // doc; arm bodies name no ability constant): pairwise
        // first-occurrence positions let a spyglass/trident swap
        // -- or a live alternative sinking behind a dead one in
        // its group -- pass while breaking the order this test
        // exists to pin. Trident precedes disarm and harvest
        // precedes spyglass for the same live-first reason.
        let expected = [
            "SHEARS_CARVE",
            "SHOVEL_DOUSE",
            "FIRESTARTER_LIGHT",
            "BRUSH_BRUSH",
            "SHEARS_TRIM",
            "SWORD_SWEEP",
            "TRIDENT_THROW",
            "SHEARS_DISARM",
            "SHEARS_HARVEST",
            "SPYGLASS_SCOPE",
            "FISHING_ROD_CAST",
            "SHEARS_DIG",
            "SHEARS_REMOVE_ARMOR",
        ];
        let source = include_str!("item_abilities.rs");
        let match_body = source
            .split_once("match ability.len() {")
            .expect("ability length dispatch present")
            .1
            .split_once("/// Whether using this firestarter")
            .expect("firestarter_consumed follows the table")
            .0;
        let mut arms: Vec<&str> = Vec::new();
        let mut groups: Vec<usize> = Vec::new();
        for raw_line in match_body.lines() {
            let line = raw_line.trim();
            if line.starts_with("//") {
                continue;
            }
            // Length-group headers sit at the match's own
            // indent (8 spaces) with a leading number then
            // `=>`; inner arms are indented further (ability
            // constants, and the firestarter arm's item-length
            // dispatch), so indent is what tells a group
            // header from an inner length arm.
            if raw_line.starts_with("        ")
                && !raw_line.starts_with("         ")
            {
                if let Some((head, _)) = line.split_once("=>") {
                    if let Ok(len) = head.trim().split_whitespace().next().unwrap_or("").parse() {
                        groups.push(len);
                    }
                }
            }
            for token in line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                if let Some(name) = expected.iter().copied().find(|&name| name == token) {
                    arms.push(name);
                }
            }
        }
        assert_eq!(arms, expected);
        assert_eq!(groups, [12, 17, 11, 13, 14, 16, 10, 19]);
        // Every constant's length is its group's literal: the
        // patterns cannot spell `SHEARS_DIG.len()`, so a rename
        // that changes a length must fail here instead of
        // silently ungrouping the arm into the wildcard.
        for (ability, len) in [
            (SHEARS_CARVE, 12),
            (SHOVEL_DOUSE, 12),
            (FIRESTARTER_LIGHT, 17),
            (BRUSH_BRUSH, 11),
            (SHEARS_TRIM, 11),
            (SWORD_SWEEP, 11),
            (TRIDENT_THROW, 13),
            (SHEARS_DISARM, 13),
            (SHEARS_HARVEST, 14),
            (SPYGLASS_SCOPE, 14),
            (FISHING_ROD_CAST, 16),
            (SHEARS_DIG, 10),
            (SHEARS_REMOVE_ARMOR, 19),
        ] {
            assert_eq!(ability.len(), len, "{ability} length group");
        }
        // The length-grouped arms keep their verdicts in the live
        // item-on-block query sequence, fallthrough included.
        let items = Items::for_tests(HashMap::new());
        for (item, expected) in [
            ("minecraft:shears", [true, false, false, false]),
            ("minecraft:fire_charge", [false, true, false, false]),
            ("minecraft:brush", [false, false, true, false]),
            ("minecraft:iron_shovel", [false, false, false, true]),
            ("minecraft:stick", [false, false, false, false]),
        ] {
            let verdicts = [
                items.vanilla_can_perform(item, "shears_carve"),
                items.vanilla_can_perform(item, "firestarter_light"),
                items.vanilla_can_perform(item, "brush_brush"),
                items.vanilla_can_perform(item, "shovel_douse"),
            ];
            assert_eq!(verdicts, expected, "{item} item-on-block sequence");
        }
        // Same for the server air-use query sequence
        // (trident -> spyglass -> brush -> fishing rod).
        for (item, expected) in [
            ("minecraft:trident", [true, false, false, false]),
            ("minecraft:spyglass", [false, true, false, false]),
            ("minecraft:brush", [false, false, true, false]),
            ("minecraft:fishing_rod", [false, false, false, true]),
            ("minecraft:stick", [false, false, false, false]),
        ] {
            let verdicts = [
                items.vanilla_can_perform(item, "trident_throw"),
                items.vanilla_can_perform(item, "spyglass_scope"),
                items.vanilla_can_perform(item, "brush_brush"),
                items.vanilla_can_perform(item, "fishing_rod_cast"),
            ];
            assert_eq!(verdicts, expected, "{item} air-use sequence");
        }
    }

    #[test]
    fn length_dispatch_never_grants_by_length_alone() {
        // Regression for the length-first dispatch: a same-length
        // near miss must not inherit its group's verdict. Every
        // row's ability with the first or last byte mutated (same
        // length, so it lands in the same group -- including the
        // unique-length guard arms 10/16/17/19) is false for the
        // very item that passes the real ability, and must not
        // consult tags on the way (the tag rows' near misses
        // included: a mutated shovel_douse/sword_sweep never
        // reaches `contains`).
        for (item, ability) in ALL_ROWS {
            for mutated in [
                format!("x{}", &ability[1..]),
                format!("{}x", &ability[..ability.len() - 1]),
            ] {
                assert_eq!(mutated.len(), ability.len());
                assert!(
                    !vanilla_can_perform(item, &mutated, &PanicTags),
                    "{item} must not perform near-miss {mutated:?}"
                );
            }
        }
        // Unknown names whose length collides with a group, and
        // lengths with no group at all, are false for every
        // literal item -- the wildcard, not a group verdict.
        for len in [9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20] {
            let unknown = "a".repeat(len);
            for item in [
                "minecraft:shears",
                "minecraft:brush",
                "minecraft:fire_charge",
                "minecraft:trident",
                "minecraft:spyglass",
                "minecraft:fishing_rod",
            ] {
                assert!(
                    !vanilla_can_perform(item, &unknown, &PanicTags),
                    "{item} must not perform unknown {unknown:?}"
                );
            }
        }
    }

    #[test]
    fn same_length_prefix_near_misses_are_not_the_vanilla_item() {
        // The length gate admits exactly three total lengths
        // per literal item, so a same-length mutation reaches
        // the byte compare past the gate. Mutations in the
        // path half were pinned (`minecraft:fire_chargx` and
        // kin); mutations in the prefix half were not: a
        // namespace one byte off `minecraft` at the same
        // length (`minecrafx:shears`, `minecraft;shears`) or
        // a wrong empty-namespace marker (`;shears`) is a
        // foreign item, and an identity check that keyed on
        // the path alone -- or stripped any 10-byte prefix
        // without comparing it -- would admit it while every
        // pinned corpus row kept passing. Every literal item,
        // every spelling, first and last byte mutated at the
        // same length.
        for path in [
            SHEARS_ITEM,
            FLINT_AND_STEEL_ITEM,
            FIRE_CHARGE_ITEM,
            BRUSH_ITEM,
            SPYGLASS_ITEM,
            TRIDENT_ITEM,
            FISHING_ROD_ITEM,
        ] {
            for spelling in [
                path.to_owned(),
                format!(":{path}"),
                format!("minecraft:{path}"),
            ] {
                assert!(is_vanilla_item(&spelling, path), "{spelling}");
                if path == SHEARS_ITEM {
                    assert!(is_shears(&spelling), "{spelling}");
                }
                for mutated in [
                    format!("x{}", &spelling[1..]),
                    format!("{}x", &spelling[..spelling.len() - 1]),
                ] {
                    assert_eq!(mutated.len(), spelling.len());
                    assert!(
                        !is_vanilla_item(&mutated, path),
                        "{mutated:?} is not {spelling}"
                    );
                    if path == SHEARS_ITEM {
                        assert!(!is_shears(&mutated), "{mutated:?} is not {spelling}");
                    }
                }
            }
        }
        // The named prefix near misses through the public
        // gates, gate/consumed agreement included: a mutated
        // namespace is a foreign item, never the vanilla one
        // with a spelling quirk.
        for item in [
            "minecrafx:shears",
            "minecraft;shears",
            ";shears",
            "minecraft:shearz",
        ] {
            assert!(
                !vanilla_can_perform(item, SHEARS_DIG, &PanicTags),
                "{item:?} is not shears"
            );
        }
        for item in [
            "minecrafx:fire_charge",
            "minecraft;fire_charge",
            ";fire_charge",
            "minecraft:fire_chargx",
        ] {
            assert!(
                !vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags),
                "{item:?} is not a firestarter"
            );
            assert!(!firestarter_consumed(item), "{item:?} is not spent");
        }
    }

    #[test]
    fn shears_pattern_rejects_canonical_length_collisions() {
        // Regression for the shears arms' generic-helper call:
        // they dispatched on the length difference, then
        // compared a prefixed spelling in two pieces, where
        // the pattern arms answer with one length dispatch
        // plus one fixed-length compare. Shears now matches
        // its three spellings as patterns through `is_shears`
        // (standalone asm in that wrapper's doc). Verdicts
        // cannot observe the saved compare, so pin the
        // wrapper's shape in source (same style as the
        // firestarter-arm test) plus the collision verdicts
        // the pattern form must not change: a canonical item
        // at the canonical shears length
        // (`minecraft:bucket`, asked as shears on the live
        // item-on-block path) is not shears.
        let source = include_str!("item_abilities.rs");
        let body = source
            .split_once("fn is_shears(item: &str) -> bool {")
            .expect("is_shears present")
            .1
            .split_once("\n}\n")
            .expect("is_shears closes")
            .0;
        assert!(
            body.contains("matches!(item, SHEARS_ITEM | \":shears\" | \"minecraft:shears\")"),
            "is_shears must match its three spellings: {body}"
        );
        assert!(
            !body.contains("is_vanilla_item"),
            "the generic helper reintroduces the two-piece compare: {body}"
        );
        // Canonical collisions: same total length as the real
        // spelling, different path -- false, through the
        // public gates, the wrapper and the reference helper.
        assert!(!is_vanilla_item("minecraft:stick", BRUSH_ITEM));
        assert!(!is_vanilla_item("minecraft:bucket", SHEARS_ITEM));
        assert!(!is_shears("minecraft:bucket"));
        assert!(!vanilla_can_perform(
            "minecraft:stick",
            BRUSH_BRUSH,
            &PanicTags
        ));
        assert!(!vanilla_can_perform(
            "minecraft:bucket",
            SHEARS_DIG,
            &PanicTags
        ));
        // Suffix matches but prefix does not: a foreign
        // 9-byte namespace is still not the vanilla item, so
        // the pattern form did not drop the prefix verdict.
        assert!(!is_vanilla_item("minecrafx:shears", SHEARS_ITEM));
        assert!(!is_vanilla_item("minecraft;shears", SHEARS_ITEM));
        assert!(!is_shears("minecrafx:shears"));
        assert!(!is_shears("minecraft;shears"));
        // The true canonical spelling still passes, for every
        // literal item and through the wrapper.
        for path in [
            SHEARS_ITEM,
            FLINT_AND_STEEL_ITEM,
            FIRE_CHARGE_ITEM,
            BRUSH_ITEM,
            SPYGLASS_ITEM,
            TRIDENT_ITEM,
            FISHING_ROD_ITEM,
        ] {
            assert!(is_vanilla_item(&format!("minecraft:{path}"), path));
        }
        assert!(is_shears("minecraft:shears"));
        // A multibyte item at a canonical-collision length
        // whose byte 10 is inside a char: the fixed-length
        // compare answers a plain false -- `str` indexing
        // would panic here, and `get(10..)` paid a boundary
        // check on every collision to avoid that.
        let crossing = "123456789\u{e9}12345";
        assert_eq!(crossing.len(), SHEARS_ITEM.len() + 10);
        assert!(!crossing.is_char_boundary(10));
        assert!(!is_vanilla_item(crossing, SHEARS_ITEM));
        assert!(!is_shears(crossing));
    }

    #[test]
    fn shears_pattern_answers_multibyte_collisions_without_panic() {
        // Regression for the prefixed arms' boundary checks:
        // the generic helper's canonical arm ran `get(10..)`
        // (a char-boundary test) on every canonical-length
        // collision and its empty-namespace arm ran
        // `strip_prefix(':')`'s char decode on every
        // `+1`-length collision, although the length gate
        // already proved the byte indexes in bounds. The
        // `is_shears` pattern form compares fixed-length
        // spellings, so it pays neither check. Verdicts
        // cannot observe the saved checks, so pin the
        // wrapper's shape in source (same style as the tests
        // above) plus the multibyte verdicts fixed-length
        // equality must keep: a non-boundary byte 0/10 is a
        // plain false, never a panic and never shears.
        let source = include_str!("item_abilities.rs");
        let body = source
            .split_once("fn is_shears(item: &str) -> bool {")
            .expect("is_shears present")
            .1
            .split_once("\n}\n")
            .expect("is_shears closes")
            .0;
        assert!(
            body.contains("matches!(item, SHEARS_ITEM | \":shears\" | \"minecraft:shears\")"),
            "is_shears must match its three spellings: {body}"
        );
        assert!(
            !body.contains("get(10..)")
                && !body.contains("strip_prefix")
                && !body.contains("as_bytes"),
            "the pattern form must not pay boundary checks: {body}"
        );
        // Multibyte lead at the empty-namespace collision
        // length (`shears` + 1): byte 0 is not `:` and byte 1
        // is not a char boundary -- false, no panic, through
        // the public gate and the consumed split alike.
        let lead = "\u{e9}12345";
        assert_eq!(lead.len(), SHEARS_ITEM.len() + 1);
        assert!(!lead.is_char_boundary(1));
        assert!(!is_vanilla_item(lead, SHEARS_ITEM));
        assert!(!is_shears(lead));
        assert!(!vanilla_can_perform(lead, SHEARS_DIG, &PanicTags));
        let lead_fire = "\u{e9}1234567890";
        assert_eq!(lead_fire.len(), FIRE_CHARGE_ITEM.len() + 1);
        assert!(!firestarter_consumed(lead_fire));
        // Multibyte tail inside the suffix of a canonical-
        // length collision whose prefix is exact: the suffix
        // bytes differ from the ASCII path, so false.
        let tail = "minecraft:shea\u{e9}";
        assert_eq!(tail.len(), SHEARS_ITEM.len() + 10);
        assert!(!is_vanilla_item(tail, SHEARS_ITEM));
        assert!(!is_shears(tail));
        assert!(!vanilla_can_perform(tail, SHEARS_DIG, &PanicTags));
        // The exact prefixed spellings still pass for every
        // literal item (and through the wrapper), so the
        // pattern form did not narrow the accepted set.
        for path in [
            SHEARS_ITEM,
            FLINT_AND_STEEL_ITEM,
            FIRE_CHARGE_ITEM,
            BRUSH_ITEM,
            SPYGLASS_ITEM,
            TRIDENT_ITEM,
            FISHING_ROD_ITEM,
        ] {
            assert!(is_vanilla_item(&format!(":{path}"), path));
            assert!(is_vanilla_item(&format!("minecraft:{path}"), path));
        }
        assert!(is_shears(":shears"));
        assert!(is_shears("minecraft:shears"));
    }

    #[test]
    fn shorter_item_is_not_a_shears_spelling() {
        // Regression for the length-difference gate: the
        // generic helper subtracted the path length (wrapping,
        // after a checked form's underflow guard), so a
        // shorter item reached its wildcard by wrapping near
        // `usize::MAX`. The `is_shears` pattern form
        // dispatches on the item length itself, so no
        // subtraction -- and no aliasing of a spelling length
        // -- exists on the live path. Verdicts cannot observe
        // the saved subtraction, so pin the wrapper's shape
        // in source (same style as the tests above) plus the
        // shorter-than-path verdicts, truncations and
        // prefixed truncations included, for every literal
        // item -- through the wrapper and the public gates
        // too, where an alias would grant the ability.
        let source = include_str!("item_abilities.rs");
        let body = source
            .split_once("fn is_shears(item: &str) -> bool {")
            .expect("is_shears present")
            .1
            .split_once("\n}\n")
            .expect("is_shears closes")
            .0;
        assert!(
            body.contains("matches!(item, SHEARS_ITEM | \":shears\" | \"minecraft:shears\")"),
            "is_shears must match its three spellings: {body}"
        );
        assert!(
            !body.contains("wrapping_sub") && !body.contains("checked_sub"),
            "the pattern form must not subtract lengths: {body}"
        );
        for path in [
            SHEARS_ITEM,
            FLINT_AND_STEEL_ITEM,
            FIRE_CHARGE_ITEM,
            BRUSH_ITEM,
            SPYGLASS_ITEM,
            TRIDENT_ITEM,
            FISHING_ROD_ITEM,
        ] {
            for n in 0..path.len() {
                for item in [&path[..n], &format!(":{}", &path[..n])] {
                    if item.len() >= path.len() {
                        continue;
                    }
                    assert!(
                        !is_vanilla_item(item, path),
                        "{item:?} is shorter than {path}, not a spelling of it"
                    );
                    if path == SHEARS_ITEM {
                        assert!(!is_shears(item), "{item:?} is not a shears spelling");
                    }
                }
            }
            // The spellings themselves still pass, so the
            // pattern form did not narrow the accepted set.
            assert!(is_vanilla_item(path, path));
            assert!(is_vanilla_item(&format!(":{path}"), path));
            assert!(is_vanilla_item(&format!("minecraft:{path}"), path));
        }
        assert!(is_shears("shears"));
        assert!(is_shears(":shears"));
        assert!(is_shears("minecraft:shears"));
        for item in ["", "s", "shear", ":shear", "fire", "fire_charg"] {
            assert!(!is_shears(item), "{item:?} is not shears");
            assert!(
                !vanilla_can_perform(item, SHEARS_DIG, &PanicTags),
                "{item:?} is not shears"
            );
            assert!(
                !vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags),
                "{item:?} is not a firestarter"
            );
            assert!(!firestarter_consumed(item), "{item:?} is not spent");
        }
    }

    #[test]
    fn firestarter_consumed_matches_spellings_not_helper_compared() {
        // Regression for the consume split's two-piece compare:
        // it delegated to `is_vanilla_item`, so a prefixed
        // spelling paid suffix-then-prefix (or marker-then-
        // suffix) compares where the `firestarter_light` arm
        // already answers each spelling with one fixed-length
        // compare; the hand-written `match item.len()` after
        // that kept three length literals a constant rename
        // could drift from the spellings. It now matches the
        // three spellings as patterns, which the compiler
        // length-dispatches to the identical body. Verdicts
        // cannot observe the extra compare or the literals,
        // so pin the shape in source (same style as the
        // firestarter-arm test) plus the length-collision
        // verdicts.
        assert_eq!(
            [
                FIRE_CHARGE_ITEM.len(),
                FIRE_CHARGE_ITEM.len() + 1,
                FIRE_CHARGE_ITEM.len() + 10,
            ],
            [11, 12, 21]
        );
        let source = include_str!("item_abilities.rs");
        let body = source
            .split_once("pub fn firestarter_consumed(item: &str) -> bool {")
            .expect("firestarter_consumed present")
            .1
            .split_once("\n}\n")
            .expect("firestarter_consumed closes")
            .0;
        assert!(
            body.contains(
                "matches!(\n        item,\n        FIRE_CHARGE_ITEM | \":fire_charge\" | \"minecraft:fire_charge\"\n    )"
            ),
            "firestarter_consumed must match its three spellings: {body}"
        );
        assert!(
            !body.contains("is_vanilla_item"),
            "the generic helper reintroduces the two-piece compare: {body}"
        );
        assert!(
            !body.contains("match item.len()"),
            "hand-written length literals can drift from the spellings: {body}"
        );
        // Collision verdicts: an unrelated item at each
        // spelling length is not spent, and neither is a
        // same-length prefix near miss; the real spellings
        // still are, agreeing with the gate.
        for item in [
            "minecraft:diamond_axe", // 21, canonical length
            ":diamond_axe",          // 12, empty-namespace length
            "fire_chargx",           // 11, bare length
            "minecrafx:fire_charge",
            "minecraft;fire_charge",
            ";fire_charge",
            "minecraft:flint_and_steel",
            "flint_and_steel",
        ] {
            assert!(!firestarter_consumed(item), "{item:?} is not spent");
        }
        for item in ["fire_charge", ":fire_charge", "minecraft:fire_charge"] {
            assert!(firestarter_consumed(item), "{item} is spent");
            assert!(vanilla_can_perform(item, FIRESTARTER_LIGHT, &PanicTags));
        }
    }

    #[test]
    fn literal_arms_match_spellings_not_the_generic_helper() {
        // Regression for the literal arms' helper call:
        // brush/trident/spyglass/fishing rod each went through
        // the generic length-difference helper, paying its
        // dispatch plus a two-piece prefixed compare -- and,
        // shared by five item constants, the helper was
        // outlined as one generic body (standalone `rustc -O`
        // asm of the whole table: a 63-instruction helper with
        // two `bcmp` calls, tail-called from the table) instead
        // of collapsing to the fixed-length compares its doc
        // claimed. Those four arms now match their three
        // spellings as patterns, which the compiler
        // length-dispatches (brush arm standalone: 37
        // instructions / 5 branches through the helper
        // specialised, 29 / 3 as patterns); shears, shared by
        // six arms, matches the same pattern form through the
        // dedicated `is_shears` wrapper (37 / 5 through the
        // helper specialised, 28 / 3 as patterns), so no
        // production arm calls the generic helper at all.
        // Verdicts cannot
        // observe the call, so pin the arms' shape in source
        // (same style as the firestarter-arm test) plus the
        // spelling/collision verdicts.
        let source = include_str!("item_abilities.rs");
        let match_body = source
            .split_once("match ability.len() {")
            .expect("ability length dispatch present")
            .1
            .split_once("/// Whether using this firestarter")
            .expect("firestarter_consumed follows the table")
            .0;
        for pattern in [
            "matches!(item, BRUSH_ITEM | \":brush\" | \"minecraft:brush\")",
            "matches!(item, TRIDENT_ITEM | \":trident\" | \"minecraft:trident\")",
            "matches!(item, SPYGLASS_ITEM | \":spyglass\" | \"minecraft:spyglass\")",
            "matches!(item, FISHING_ROD_ITEM | \":fishing_rod\" | \"minecraft:fishing_rod\")",
        ] {
            assert!(
                match_body.contains(pattern),
                "single-ability arm must match its spellings: {pattern}"
            );
        }
        for constant in [
            "SHEARS_ITEM",
            "BRUSH_ITEM",
            "TRIDENT_ITEM",
            "SPYGLASS_ITEM",
            "FISHING_ROD_ITEM",
        ] {
            assert!(
                !match_body.contains(&format!("is_vanilla_item(item, {constant})")),
                "the generic helper reintroduces the outlined body for {constant}"
            );
        }
        // The six shears arms share the one pattern wrapper,
        // and no production arm calls the generic helper.
        assert!(
            source.contains(
                "matches!(item, SHEARS_ITEM | \":shears\" | \"minecraft:shears\")"
            ),
            "is_shears must match its three spellings"
        );
        assert_eq!(match_body.matches("is_shears(item)").count(), 6);
        assert_eq!(match_body.matches("is_vanilla_item(item,").count(), 0);
        // Verdicts: the three spellings pass for each pattern
        // arm, and same-length collisions / prefix near misses
        // / foreign namespaces stay false -- the pattern form
        // accepts exactly the helper's set.
        for (path, ability) in [
            ("shears", SHEARS_DIG),
            ("brush", BRUSH_BRUSH),
            ("trident", TRIDENT_THROW),
            ("spyglass", SPYGLASS_SCOPE),
            ("fishing_rod", FISHING_ROD_CAST),
        ] {
            for spelling in [path.to_owned(), format!(":{path}"), format!("minecraft:{path}")] {
                assert!(
                    vanilla_can_perform(&spelling, ability, &PanicTags),
                    "{spelling} must perform {ability}"
                );
            }
            for spelling in [
                format!("example:{path}"),
                format!("minecrafx:{path}"),
                format!("minecraft;{path}"),
                format!(";{path}"),
                format!("minecraft:{}x", &path[..path.len() - 1]),
                format!(":{}x", &path[..path.len() - 1]),
                format!("{}x", &path[..path.len() - 1]),
            ] {
                assert!(
                    !vanilla_can_perform(&spelling, ability, &PanicTags),
                    "{spelling:?} must not perform {ability}"
                );
            }
        }
        // Every shears spelling passes every shears ability,
        // not only the dig arm in the loop above: the wrapper
        // is the one owner all six arms read.
        for spelling in ["shears", ":shears", "minecraft:shears"] {
            for ability in [
                SHEARS_DIG,
                SHEARS_HARVEST,
                SHEARS_REMOVE_ARMOR,
                SHEARS_CARVE,
                SHEARS_DISARM,
                SHEARS_TRIM,
            ] {
                assert!(
                    vanilla_can_perform(spelling, ability, &PanicTags),
                    "{spelling} must perform {ability}"
                );
            }
        }
        // The live collisions: canonical items at a pattern
        // arm's spelling length are not that item.
        assert!(!vanilla_can_perform(
            "minecraft:bucket",
            SHEARS_CARVE,
            &PanicTags
        ));
        assert!(!vanilla_can_perform("minecraft:stick", BRUSH_BRUSH, &PanicTags));
        assert!(!vanilla_can_perform("minecraft:diamond", TRIDENT_THROW, &PanicTags));
        assert!(!vanilla_can_perform("minecraft:crossbow", SPYGLASS_SCOPE, &PanicTags));
        assert!(!vanilla_can_perform(
            "minecraft:diamond_axe",
            FISHING_ROD_CAST,
            &PanicTags
        ));
    }

    #[test]
    fn concrete_loot_path_and_inline_surfaces_stay_pinned() {
        // Regression gap in the verdict tests above: they
        // cannot observe how the table is reached, so two
        // speed regressions would pass every one of them.
        // Coercing the loot path's concrete `self` to
        // `&dyn LootTags` (or routing it through the public
        // wrapper) keeps every verdict while putting the two
        // tag rows back behind the vtable the generic inner
        // exists to avoid (see its doc: concrete `contains`
        // is a direct, inlinable call; `dyn` is an indirect
        // call the compiler cannot devirtualise). Dropping
        // `#[inline]` from the inner, either public surface
        // or the `Items` method likewise keeps every verdict
        // while losing the cross-crate collapse the live
        // action gates rely on, and dropping `#[must_use]`
        // (the shears wrapper included: it was the one
        // production gate that lacked it) lets a caller
        // discard the gate verdict silently.
        // Pin the shapes in source, same style as the arm
        // tests above, plus the tag-row verdicts both paths
        // must keep giving.
        let source = include_str!("item_abilities.rs");
        for shape in [
            "#[inline]\n#[must_use]\nfn is_shears(item: &str) -> bool {",
            "#[inline]\n#[must_use]\nfn vanilla_can_perform_inner<T: LootTags + ?Sized>(item: &str, ability: &str, tags: &T) -> bool {",
            "#[inline]\n#[must_use]\npub fn vanilla_can_perform(item: &str, ability: &str, tags: &dyn LootTags) -> bool {\n    vanilla_can_perform_inner(item, ability, tags)\n}",
            "#[inline]\n#[must_use]\npub fn firestarter_consumed(item: &str) -> bool {",
            "    #[inline]\n    #[must_use]\n    pub(crate) fn vanilla_can_perform(&self, item: &str, ability: &str) -> bool {",
        ] {
            assert!(source.contains(shape), "pinned surface shape lost: {shape}");
        }
        // The `Items` impl (before the test module, so this
        // test's own strings are outside the slice) must
        // delegate with concrete `self`, never a dyn
        // coercion.
        let items_impl = source
            .split_once("impl Items {")
            .expect("Items impl present")
            .1
            .split_once("\n#[cfg(test)]\nmod tests")
            .expect("test module follows the Items impl")
            .0;
        assert!(
            items_impl.contains("vanilla_can_perform_inner(item, ability, self)"),
            "loot path must delegate with concrete self: {items_impl}"
        );
        assert!(
            !items_impl.contains("as &dyn"),
            "dyn coercion reintroduces the vtable on the loot path: {items_impl}"
        );
        // Both paths still answer the tag rows, so the pin
        // above is guarding a live split, not dead shapes.
        let items = Items::for_tests(HashMap::new());
        assert!(items.vanilla_can_perform("minecraft:diamond_sword", "sword_sweep"));
        assert!(items.vanilla_can_perform("minecraft:iron_shovel", "shovel_douse"));
        let dyn_tags: &dyn LootTags = &items;
        assert!(vanilla_can_perform(
            "minecraft:diamond_sword",
            "sword_sweep",
            dyn_tags
        ));
        assert!(vanilla_can_perform(
            "minecraft:iron_shovel",
            "shovel_douse",
            dyn_tags
        ));
    }

    #[test]
    fn ability_length_groups_are_compile_time_pinned() {
        // Regression for the dispatch's length literals: the
        // arm-order test above pins every constant's length,
        // but only when tests run -- a production build that
        // never runs them would ship a length-changing rename
        // as a silently ungrouped arm answering `false` for a
        // real ability. The const asserts above the table make
        // that rename a compile error in every build. Pin
        // their shape in the production slice only (before the
        // test module, so this test's own strings cannot
        // self-match): one assert per ability, in dispatch
        // group order, each naming its group's length. Moving
        // them under `#[cfg(test)]`, dropping one, or
        // reordering them away from the dispatch fails here;
        // changing a length itself fails at compile time
        // before this test ever runs.
        let source = include_str!("item_abilities.rs");
        let production = source
            .split_once("\n#[cfg(test)]\nmod tests")
            .expect("test module present")
            .0;
        assert!(
            production.contains("const _: () = {"),
            "compile-time length pins must stay in production code"
        );
        let mut previous = 0;
        for (ability, name, len) in [
            (SHEARS_CARVE, "SHEARS_CARVE", 12),
            (SHOVEL_DOUSE, "SHOVEL_DOUSE", 12),
            (FIRESTARTER_LIGHT, "FIRESTARTER_LIGHT", 17),
            (BRUSH_BRUSH, "BRUSH_BRUSH", 11),
            (SHEARS_TRIM, "SHEARS_TRIM", 11),
            (SWORD_SWEEP, "SWORD_SWEEP", 11),
            (TRIDENT_THROW, "TRIDENT_THROW", 13),
            (SHEARS_DISARM, "SHEARS_DISARM", 13),
            (SHEARS_HARVEST, "SHEARS_HARVEST", 14),
            (SPYGLASS_SCOPE, "SPYGLASS_SCOPE", 14),
            (FISHING_ROD_CAST, "FISHING_ROD_CAST", 16),
            (SHEARS_DIG, "SHEARS_DIG", 10),
            (SHEARS_REMOVE_ARMOR, "SHEARS_REMOVE_ARMOR", 19),
        ] {
            assert_eq!(ability.len(), len, "{ability} length group");
            let pin = format!("assert!({name}.len() == {len});");
            let position = production
                .find(&pin)
                .unwrap_or_else(|| panic!("missing compile-time pin: {pin}"));
            assert!(
                position > previous,
                "length pins must stay in dispatch order: {pin}"
            );
            previous = position;
        }
        // The pinned dispatch still answers every row, so the
        // pins guard the live table, not a dead shape.
        for (item, ability) in ALL_ROWS {
            assert!(
                vanilla_can_perform(item, ability, &FakeTags),
                "{item} must perform {ability}"
            );
        }
    }
}

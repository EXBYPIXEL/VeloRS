//! Answer the item engine's merged tag reads through `LootTags`.
//!
//! Visibility (grep `src/` + `crates/`, 2026-12-17): this module is
//! private (`mod loot_tags;` in `lib.rs`), declares no `pub` items,
//! and every helper is private — there is no pub surface here to
//! demote. The sole externally visible surface is the
//! `LootTags for Items` trait impl, whose method visibility is
//! fixed by the trait in `horizon-world` and cannot be narrowed
//! in this file. Of its methods, only `contains` has a proven
//! production caller: `src/items.rs:5805` `item_can_perform` ->
//! `item_abilities::vanilla_can_perform(.., item_catalog())`
//! (`crates/horizon-items/src/item_abilities.rs:208-209`
//! `tags.contains(..)`; e.g. `src/items.rs:1437` `shovel_douse`)
//! (production-proven for `shovel_douse`/`douses_campfires`; the
//! `sword_sweep`/`swords` branch has no Bedrock classifier and is
//! reachable only via a loot `can_item_perform` condition), plus
//! the in-crate `Items::vanilla_can_perform` from
//! `loot_query::stock_condition`. `members`/`tag_names`/
//! `damage_type_in_tag` on `Items` have no direct production
//! caller in that grep — only this file's tests and trait-contract
//! reachability (an `&Items` is lent as `&dyn LootTags` to
//! `native_invoke_loot_condition`/`native_invoke_loot_function`
//! in `crates/horizon-items/src/items.rs`, whose Bedrock
//! callbacks are inert) — so they are not claimed live.
//!
//! Blocker outside this file: this impl is not the sole tag-read
//! owner. `Items::tag_members` (`items.rs:2053`),
//! `item_in_tag` (`items.rs:2070`) and `holder_set`
//! (`items.rs:2099`) in `crates/horizon-items/src/items.rs`
//! read the same ordered/set maps directly for `location_check` and other callers, bypassing
//! this impl (no Bedrock ability fallback, no set-only or
//! alternate-spelling resolution), so the two owners can disagree
//! on one tag. Merging them means editing that caller file under
//! its integrator; until then no sole-owner claim is made here.
//!
//! Bedrock harmonization: the Bedrock catalog (`src/items.rs`
//! `item_catalog`) is built from Bedrock tables and ships no Java tag
//! files, so the two item tags Horizon's ability table reads
//! (`minecraft:swords`, `minecraft:douses_campfires`) are absent from
//! its `item_tag_order`. When — and only when — a loaded tag is absent,
//! this impl answers those two with their vanilla Bedrock 1.21.50
//! members (the six tool tiers), so production ability checks read
//! tags through this one owner instead of a local duplicate in
//! `src/items.rs`. A loaded tag always wins, including a loaded empty
//! tag (a data pack that empties `swords` really empties it).
//!
//! Like Horizon's `LootData` owner (`loot/tags.rs`), query names and
//! member ids are canonicalised through the one
//! `horizon_core::identifier::Identifier` owner, so Bedrock's bare,
//! empty-namespace and `#` spellings (`swords`, `:swords`, `#swords`,
//! `diamond_sword`) name the same tag/member as the stored canonical
//! form. An exact stored key still wins over its canonical form, and
//! an invalid identifier stays unknown rather than being guessed
//! into a vanilla name. That includes the empty path: Java
//! `Identifier.parse("")` is `minecraft:` (empty path is a valid
//! Java identifier), but no Bedrock registry id or tag name has an
//! empty path, so `""`/`"#"` must not mint `minecraft:` — a stored
//! `""` member/key stays as written and matches nothing canonical,
//! and `tag_names` never lists a `minecraft:` that
//! `members`/`contains` would then refuse to answer for.
use crate::items::Items;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// One query id in canonical form: `None` when the text is not an
/// identifier at all, or names no registry entry (empty path, see
/// module docs). Borrowed parts only, like `holds`: building the
/// owned `Identifier` (its `Arc` plus canonical string, then a
/// second string for the result) per query was waste on the
/// production `contains` path. An already-canonical spelling (the
/// production `contains` id and tag) is borrowed as written; only
/// a bare/empty-namespace spelling allocates its canonical form.
fn canonical_query(id: &str) -> Option<Cow<'_, str>> {
    let (namespace, path) =
        horizon_core::identifier::Identifier::borrowed_parse_parts(id)?;
    if path.is_empty() {
        return None;
    }
    Some(if id.split_once(':') == Some((namespace, path)) {
        Cow::Borrowed(id)
    } else {
        Cow::Owned(format!("{namespace}:{path}"))
    })
}

/// One tag query in canonical form: the `#` holder-set spelling
/// names the same tag as the bare name.
fn canonical_tag(tag: &str) -> Option<Cow<'_, str>> {
    canonical_query(tag.strip_prefix('#').unwrap_or(tag))
}

/// The stored entry a tag query names: the exact key first, then the
/// query's canonical form (`#` stripped), then every other spelling
/// of that same identifier a loader may have stored (`#minecraft:x`,
/// and for the default namespace also `x`, `:x`, `#x`, `#:x`), in
/// that fixed order. Canonicalisation is symmetric — a tag stored
/// under the bare spelling answers the canonical query exactly as a
/// canonically stored tag answers the bare query — while a
/// deliberately non-canonical stored key is never shadowed by a
/// different spelling of the same tag. `canonical` is the caller's
/// one `canonical_tag(tag)`, lent to every map a read consults (and
/// to the ability fallback after them): each lookup re-parsing the
/// same tag was two extra charset scans on the production
/// `contains` path, whose ability tag misses the ordered map, then
/// the set map, then answers from the fallback.
fn lookup<'a, V>(tags: &'a HashMap<String, V>, tag: &str, canonical: Option<&str>) -> Option<&'a V> {
    if let Some(value) = tags.get(tag) {
        return Some(value);
    }
    let canonical = canonical?;
    // The production query is already canonical: re-getting the
    // same key would be a second hash of it per map.
    if canonical != tag {
        if let Some(value) = tags.get(canonical) {
            return Some(value);
        }
    }
    // Alternate spellings, in the fixed order above, found by
    // comparing stored keys in place: building each spelling to
    // hash-look it up allocated five strings per map on the
    // production `contains` path, where the ability tags are
    // absent from the Bedrock catalog (13 item tags) and every
    // spelling misses. The scan runs only after the exact and
    // canonical hash hits miss, so a canonically stored tag --
    // every loader/`set_tags` tag -- never pays it.
    let path = canonical.strip_prefix("minecraft:");
    let mut best: Option<(u8, &V)> = None;
    for (key, value) in tags {
        let rank = if key.strip_prefix('#') == Some(canonical) {
            0
        } else if let Some(path) = path {
            if key == path {
                1
            } else if key.strip_prefix(':') == Some(path) {
                2
            } else if key.strip_prefix('#') == Some(path) {
                3
            } else if key.strip_prefix("#:") == Some(path) {
                4
            } else {
                continue;
            }
        } else {
            continue;
        };
        if best.is_none_or(|(best_rank, _)| rank < best_rank) {
            if rank == 0 {
                return Some(value);
            }
            best = Some((rank, value));
        }
    }
    best.map(|(_, value)| value)
}

/// Members in stored order, canonicalised and deduplicated at first
/// occurrence (`TagLoader`'s resolved order). A stored id that is
/// not an identifier is kept as written; `contains` never matches it.
fn canonical_members<'a>(members: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // Dedup is a linear scan while the tag is small (hashing plus a
    // clone into the set would cost more than the compares it
    // saves), then a set: a large resolved tag (`mineable/pickaxe`
    // shape, hundreds of members) made every `members` read
    // quadratic in its member count.
    let mut seen: Option<HashSet<String>> = None;
    for member in members {
        let member = canonical_query(member)
            .map(Cow::into_owned)
            .unwrap_or_else(|| member.to_owned());
        let duplicate = match &mut seen {
            Some(seen) => !seen.insert(member.clone()),
            None => out.contains(&member),
        };
        if duplicate {
            continue;
        }
        out.push(member);
        if seen.is_none() && out.len() == 128 {
            seen = Some(out.iter().cloned().collect());
        }
    }
    out
}

/// Vanilla members of the two ability item tags, for a catalog with
/// no loaded tag of that name (see module docs). `None` for any
/// other tag: absence stays absence.
const BEDROCK_TOOL_TIERS: [&str; 6] =
    ["wooden", "stone", "iron", "golden", "diamond", "netherite"];

/// The two ability tags and their member suffixes: the one owner
/// `bedrock_ability_tag`, `bedrock_ability_contains` and the
/// `tag_names` listing all read, so the three cannot drift.
const BEDROCK_ABILITY_TAGS: [(&str, &str); 2] = [
    ("minecraft:swords", "_sword"),
    ("minecraft:douses_campfires", "_shovel"),
];

fn bedrock_ability_suffix(tag: &str) -> Option<&'static str> {
    BEDROCK_ABILITY_TAGS
        .iter()
        .find_map(|(name, suffix)| (*name == tag).then_some(*suffix))
}

fn bedrock_ability_tag(tag: &str) -> Option<Vec<String>> {
    let suffix = bedrock_ability_suffix(tag)?;
    Some(
        BEDROCK_TOOL_TIERS
            .iter()
            .map(|tier| format!("minecraft:{tier}{suffix}"))
            .collect(),
    )
}

/// Membership in a fallback tag without building its member list:
/// `contains` is the production path (every item-on-block
/// classification asks `shovel_douse`), so it must not allocate the
/// six member strings only to compare one id against them. `tag`
/// and `id` are already canonical, so this is exactly membership
/// in `bedrock_ability_tag(tag)` — a foreign-namespace or
/// post-1.21.50 tier (`example:diamond_sword`, `minecraft:copper_sword`)
/// is not a member.
fn bedrock_ability_contains(tag: &str, id: &str) -> bool {
    let Some(suffix) = bedrock_ability_suffix(tag) else {
        return false;
    };
    id.strip_prefix("minecraft:")
        .and_then(|path| path.strip_suffix(suffix))
        .is_some_and(|tier| BEDROCK_TOOL_TIERS.contains(&tier))
}

/// Every registry this engine holds in `TagLoader` order, by its vanilla
/// directory name.
fn ordered_tags<'a>(items: &'a Items, registry: &str) -> Option<&'a HashMap<String, Vec<String>>> {
    match registry {
        "item" => Some(&items.item_tag_order),
        "block" => Some(&items.block_tag_order),
        "fluid" => Some(&items.fluid_tag_order),
        "worldgen/biome" => Some(&items.biome_tag_order),
        "worldgen/structure" => Some(&items.structure_tag_order),
        "instrument" => Some(&items.instrument_tag_order),
        _ => None,
    }
}

/// The member-set maps, by vanilla directory name. Horizon reads
/// `contains`/`tag_names` for item/block/fluid from these sets and
/// `members` from the ordered maps above; the two are normally kept in
/// sync by `set_tags`/`with_tags`/the loaders, but both are fields
/// other lanes in this crate write directly (`item_tags` is even
/// `pub`), so a tag defined in only one of
/// them must still answer — the ordered map wins when it defines the
/// tag (a loaded-empty ordered tag really is empty, never resurrected
/// from a stale set), and the set answers only when no ordered entry
/// defines it. `entity_type`/`damage_type` are held as sets only.
fn tag_sets<'a>(items: &'a Items, registry: &str) -> Option<&'a HashMap<String, HashSet<String>>> {
    match registry {
        "item" => Some(&items.item_tags),
        "block" => Some(&items.block_tags),
        "fluid" => Some(&items.fluid_tags),
        "entity_type" => Some(&items.entity_type_tags),
        "damage_type" => Some(&items.enchantments.damage_tags),
        _ => None,
    }
}

/// The second `entity_type` owner: `Enchantments::entity_tags` is
/// loaded/seeded separately from `Items::entity_type_tags`
/// (`enchant.rs` loads `entity_type` tags into it; gameplay seeds
/// the Smite/Bane tags there), so a tag defined only there must
/// still answer — but only when the primary map does not define
/// it, so a loaded-empty primary is never resurrected from a
/// stale enchantment copy (same rule as ordered vs set above).
fn entity_tag_fallback<'a>(
    items: &'a Items,
    registry: &str,
    tag: &str,
    canonical: Option<&str>,
) -> Option<&'a HashSet<String>> {
    (registry == "entity_type")
        .then(|| lookup(&items.enchantments.entity_tags, tag, canonical))
        .flatten()
}

/// Set members canonicalised and sorted, so a roll or a hook reading a
/// set-only tag sees the same list on every call.
fn sorted_members(members: &HashSet<String>) -> Vec<String> {
    let mut members = canonical_members(members.iter().map(String::as_str));
    members.sort_unstable();
    members
}

/// Whether any stored member names the canonical `id`. Exactly
/// three spellings can: `id` itself, and for the default namespace
/// also the bare path and the empty-namespace `:path` — identifier
/// parsing performs no other normalisation, and each of those
/// three is a valid identifier naming `id` because `id` is already
/// canonical (an invalid member, including a `#tag` reference the
/// loaders did not resolve, is none of the three and names
/// nothing). Comparing spellings directly — length first, so most
/// non-members reject without a byte scan — replaces a full
/// charset-validating parse of every stored member on the
/// production `contains` path.
fn holds<'a>(mut members: impl Iterator<Item = &'a str>, id: &str) -> bool {
    let Some((namespace, path)) = id.split_once(':') else {
        return false;
    };
    members.any(|member| {
        member == id
            || (namespace == "minecraft"
                && (member == path || member.strip_prefix(':') == Some(path)))
    })
}

impl horizon_world::loot::LootTags for Items {
    fn members(&self, registry: &str, tag: &str) -> Vec<String> {
        let canonical = canonical_tag(tag);
        let canonical = canonical.as_deref();
        if registry == "enchantment" {
            return lookup(&self.enchantments.tags, tag, canonical)
                .map(|members| canonical_members(members.iter().map(|member| &**member)))
                .unwrap_or_default();
        }
        if let Some(members) =
            ordered_tags(self, registry).and_then(|tags| lookup(tags, tag, canonical))
        {
            return canonical_members(members.iter().map(String::as_str));
        }
        if let Some(members) =
            tag_sets(self, registry).and_then(|tags| lookup(tags, tag, canonical))
        {
            return sorted_members(members);
        }
        if let Some(members) = entity_tag_fallback(self, registry, tag, canonical) {
            return sorted_members(members);
        }
        // Both lookups above missed, so neither map defines this
        // tag in any spelling (`lookup` enumerates every spelling
        // that canonicalises to it): a loaded tag, even loaded
        // empty, already returned. Only now may the Bedrock
        // ability fallback answer.
        if registry == "item" {
            if let Some(members) = canonical.and_then(bedrock_ability_tag) {
                return members;
            }
        }
        Vec::new()
    }
    fn contains(&self, registry: &str, tag: &str, id: &str) -> bool {
        let Some(id) = canonical_query(id) else {
            return false;
        };
        let canonical = canonical_tag(tag);
        let canonical = canonical.as_deref();
        if registry == "enchantment" {
            return lookup(&self.enchantments.tags, tag, canonical)
                .is_some_and(|members| holds(members.iter().map(|member| &**member), &id));
        }
        if let Some(members) =
            ordered_tags(self, registry).and_then(|tags| lookup(tags, tag, canonical))
        {
            return holds(members.iter().map(String::as_str), &id);
        }
        if let Some(members) =
            tag_sets(self, registry).and_then(|tags| lookup(tags, tag, canonical))
        {
            return holds(members.iter().map(String::as_str), &id);
        }
        if let Some(members) = entity_tag_fallback(self, registry, tag, canonical) {
            return holds(members.iter().map(String::as_str), &id);
        }
        // As in `members`: both lookups missed, so no loaded
        // spelling defines the tag and the fallback may answer.
        registry == "item"
            && canonical.is_some_and(|canonical| bedrock_ability_contains(canonical, &id))
    }
    fn tag_names(&self, registry: &str) -> Option<Vec<String>> {
        // Every stored key of either owner: a tag defined only in the
        // set map answers `members`/`contains`, so a reverse read must
        // list it too.
        // Borrowed keys only: canonicalising below already builds
        // the one owned name per stored key, so cloning the keys
        // into an owned list first cloned every key twice.
        let names: Vec<&str> = if registry == "enchantment" {
            self.enchantments.tags.keys().map(String::as_str).collect()
        } else if ordered_tags(self, registry).is_some() || tag_sets(self, registry).is_some() {
            let mut names: Vec<&str> = Vec::new();
            if let Some(tags) = ordered_tags(self, registry) {
                names.extend(tags.keys().map(String::as_str));
            }
            if let Some(tags) = tag_sets(self, registry) {
                names.extend(tags.keys().map(String::as_str));
            }
            if registry == "entity_type" {
                names.extend(self.enchantments.entity_tags.keys().map(String::as_str));
            }
            names
        } else {
            // A registry this engine does not hold: unavailable, not an
            // authoritative empty list a reverse read would trust.
            return None;
        };
        // List the names `members`/`contains` answer for: the
        // canonical form of every stored key (`#` stripped, bare
        // Bedrock spellings namespaced), deduplicated — a tag stored
        // bare answers the canonical query, so a reverse read
        // (`Holder.tags()`) must find it under that name too, and two
        // spellings of one tag are one listed tag. A stored key that
        // is not an identifier is kept as written, like a member id.
        let mut names: Vec<String> = names
            .into_iter()
            .map(|name| {
                canonical_tag(name)
                    .map(Cow::into_owned)
                    .unwrap_or_else(|| name.to_owned())
            })
            .collect();
        // The Bedrock ability tags `members`/`contains` answer for
        // must be listed too, or a reverse read would miss a tag
        // membership just confirmed -- but never invented over a
        // loaded definition. `names` already holds the canonical
        // form of every stored key of either map, and every
        // spelling that canonicalises to an ability tag is one
        // `lookup` would find, so presence here is exactly
        // "defined in either map"; re-deriving it with two more
        // lookups per ability tag rescanned both maps (the
        // alternate-spelling scan, since the tags are absent from
        // the Bedrock catalog) on every reverse read.
        if registry == "item" {
            for (tag, _) in BEDROCK_ABILITY_TAGS {
                if !names.iter().any(|name| name == tag) {
                    names.push(tag.to_owned());
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        Some(names)
    }
    fn damage_type_in_tag(&self, damage_type: &str, tag: &str) -> Option<bool> {
        let damage_type = canonical_query(damage_type)?;
        let tag = canonical_tag(tag)?;
        // `Items::damage_type_in_tag` owns the bound-registry check
        // (`None` for an unbound registry or unknown damage type)
        // but reads the stored maps exactly; a tag stored under a
        // bare/`#` spelling, or holding a bare member, must still
        // answer, so a `Some(false)` is re-read through this impl's
        // canonicalising `contains`. The same exactness on the bound
        // registry itself (key or ids stored bare, as Bedrock tables
        // spell them) would turn a known damage type `None`
        // (unavailable) instead of answering, so a `None` is rescued
        // only when a canonically-bound registry really lists the
        // damage type; unbound/unknown stays `None`. The exact
        // `minecraft:damage_type` entry, when bound, is authoritative
        // (exact key wins, as in `lookup`): a type it does not list
        // stays unknown even if a bare-spelled duplicate entry lists
        // it, so alternate spellings are consulted only when no exact
        // entry is bound — and then only the first in `lookup`'s
        // fixed order (bare before empty-namespace), never their
        // union: a type listed only in the lower-precedence
        // duplicate stays unknown, as with the exact entry above.
        // Those two are the only other spellings that canonicalise
        // to `minecraft:damage_type`.
        match Items::damage_type_in_tag(self, &damage_type, &tag) {
            Some(false) if self.contains("damage_type", &tag, &damage_type) => Some(true),
            Some(answer) => Some(answer),
            None => {
                let by_registry = &self.component_registry.by_registry;
                let bound = by_registry
                    .get("minecraft:damage_type")
                    .or_else(|| by_registry.get("damage_type"))
                    .or_else(|| by_registry.get(":damage_type"))
                    .is_some_and(|registry| {
                        registry
                            .ids
                            .iter()
                            .any(|id| canonical_query(id).as_deref() == Some(&*damage_type))
                    });
                bound.then(|| self.contains("damage_type", &tag, &damage_type))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::TagRegistry;
    use horizon_world::loot::LootTags;
    use std::sync::Arc;

    #[test]
    fn canonical_query_borrows_the_already_canonical_spelling() {
        // The production `contains` id/tag are already canonical:
        // answering them must not allocate. Bare spellings own
        // their canonical form; an empty path names nothing.
        assert!(matches!(
            canonical_query("minecraft:diamond_sword"),
            Some(std::borrow::Cow::Borrowed("minecraft:diamond_sword"))
        ));
        assert!(matches!(
            canonical_tag("#minecraft:swords"),
            Some(std::borrow::Cow::Borrowed("minecraft:swords"))
        ));
        assert_eq!(
            canonical_query("diamond_sword").as_deref(),
            Some("minecraft:diamond_sword")
        );
        assert_eq!(canonical_query(""), None);
        assert_eq!(canonical_tag("#"), None);
    }

    #[test]
    fn loot_reads_use_current_registry_and_member_order() {
        let mut items = Items::for_tests(HashMap::new());
        for (kind, registry, member) in [
            (TagRegistry::Item, "item", "minecraft:stick"),
            (TagRegistry::Block, "block", "minecraft:stone"),
            (TagRegistry::Fluid, "fluid", "minecraft:water"),
        ] {
            items.set_tags(
                kind,
                HashMap::from([("test:tag".into(), vec![member.into()])]),
            );
            assert_eq!(items.members(registry, "test:tag"), [member]);
            assert!(items.contains(registry, "test:tag", member));
            assert!(!items.contains(registry, "test:missing", member));
        }
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([(
                "test:tag".into(),
                vec!["minecraft:potion".into(), "minecraft:stick".into()],
            )]),
        );
        assert_eq!(
            items.members("item", "test:tag"),
            ["minecraft:potion", "minecraft:stick"]
        );
        items.set_tags(TagRegistry::Item, HashMap::new());
        assert!(!items.contains("item", "test:tag", "minecraft:stick"));
        assert_eq!(items.members("block", "test:tag"), ["minecraft:stone"]);
    }

    #[test]
    fn every_held_registry_answers_and_an_unheld_one_is_unavailable() {
        let mut items = Items::for_tests(HashMap::new());
        items.biome_tag_order = HashMap::from([(
            "test:warm".into(),
            vec!["minecraft:desert".into(), "minecraft:savanna".into()],
        )]);
        items.structure_tag_order = HashMap::from([(
            "test:village".into(),
            vec!["minecraft:village_plains".into()],
        )]);
        items.instrument_tag_order =
            HashMap::from([("test:horns".into(), vec!["minecraft:ponder_goat_horn".into()])]);
        items.entity_type_tags = Arc::new(HashMap::from([(
            "test:undead".into(),
            ["minecraft:zombie".to_owned(), "minecraft:husk".to_owned()]
                .into_iter()
                .collect(),
        )]));
        let enchantments = Arc::make_mut(&mut items.enchantments);
        enchantments.tags = HashMap::from([(
            "test:curses".into(),
            vec![Arc::from("minecraft:binding_curse")],
        )]);
        enchantments.damage_tags = HashMap::from([(
            "test:fire".into(),
            ["minecraft:in_fire".to_owned()].into_iter().collect(),
        )]);

        // Ordered registries keep their loaded order.
        assert_eq!(
            items.members("worldgen/biome", "test:warm"),
            ["minecraft:desert", "minecraft:savanna"]
        );
        assert!(items.contains(
            "worldgen/structure",
            "test:village",
            "minecraft:village_plains"
        ));
        assert_eq!(
            items.members("instrument", "test:horns"),
            ["minecraft:ponder_goat_horn"]
        );
        assert_eq!(
            items.members("enchantment", "test:curses"),
            ["minecraft:binding_curse"]
        );
        // Set-only registries answer membership, with sorted members.
        assert_eq!(
            items.members("entity_type", "test:undead"),
            ["minecraft:husk", "minecraft:zombie"]
        );
        assert!(items.contains("damage_type", "test:fire", "minecraft:in_fire"));
        assert!(!items.contains("entity_type", "test:undead", "minecraft:pig"));
        for registry in [
            "worldgen/biome",
            "worldgen/structure",
            "instrument",
            "enchantment",
            "entity_type",
            "damage_type",
        ] {
            assert_eq!(items.tag_names(registry).map(|names| names.len()), Some(1));
        }
        // A registry this engine does not hold is unavailable, never an
        // authoritative empty list.
        assert_eq!(items.tag_names("worldgen/noise"), None);
        assert!(items.members("worldgen/noise", "test:tag").is_empty());
        assert!(!items.contains("worldgen/noise", "test:tag", "minecraft:stick"));
    }

    #[test]
    fn bedrock_ability_tags_answer_only_when_no_loaded_tag() {
        // The Bedrock catalog shape: no loaded item tags at all.
        let mut items = Items::for_tests(HashMap::new());
        assert_eq!(
            items.members("item", "minecraft:swords"),
            [
                "minecraft:wooden_sword",
                "minecraft:stone_sword",
                "minecraft:iron_sword",
                "minecraft:golden_sword",
                "minecraft:diamond_sword",
                "minecraft:netherite_sword",
            ]
        );
        assert!(items.contains("item", "minecraft:douses_campfires", "minecraft:iron_shovel"));
        assert!(!items.contains("item", "minecraft:swords", "minecraft:diamond_axe"));
        // No other absent tag is invented, in any registry.
        assert!(items.members("item", "minecraft:axes").is_empty());
        assert!(items.members("block", "minecraft:swords").is_empty());
        let names = items.tag_names("item").unwrap();
        assert!(names.iter().any(|name| name == "minecraft:swords"));
        assert!(names.iter().any(|name| name == "minecraft:douses_campfires"));

        // A loaded tag wins over the fallback, even loaded empty:
        // a data pack that empties `swords` really empties it.
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([
                ("minecraft:swords".into(), Vec::new()),
                (
                    "minecraft:douses_campfires".into(),
                    vec!["example:wet_mop".into()],
                ),
            ]),
        );
        assert!(items.members("item", "minecraft:swords").is_empty());
        assert!(!items.contains("item", "minecraft:swords", "minecraft:diamond_sword"));
        assert_eq!(
            items.members("item", "minecraft:douses_campfires"),
            ["example:wet_mop"]
        );
        assert!(!items.contains(
            "item",
            "minecraft:douses_campfires",
            "minecraft:iron_shovel"
        ));
        // Loaded names are listed once, not duplicated by the fallback.
        let names = items.tag_names("item").unwrap();
        assert_eq!(
            names.iter().filter(|name| *name == "minecraft:swords").count(),
            1
        );
    }

    #[test]
    fn bedrock_bare_and_hash_spellings_name_the_canonical_tag_and_member() {
        let mut items = Items::for_tests(HashMap::new());
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([(
                "minecraft:swords".into(),
                vec!["diamond_sword".into(), "minecraft:diamond_sword".into()],
            )]),
        );
        for spelling in ["minecraft:swords", "swords", ":swords", "#swords"] {
            // Stored members answer canonicalised, deduplicated.
            assert_eq!(items.members("item", spelling), ["minecraft:diamond_sword"]);
            assert!(items.contains("item", spelling, "diamond_sword"));
            assert!(items.contains("item", spelling, ":diamond_sword"));
        }
        assert!(items.members("item", "not a tag!").is_empty());
        assert!(!items.contains("item", "minecraft:swords", "not an id!"));

        // An exact non-canonical stored key wins over the canonical
        // one. Direct field writes: `set_tags` canonicalises both
        // spellings to `minecraft:swords`, collapsing them into one
        // entry, so the two-owner shape only exists this way.
        items.item_tag_order = HashMap::from([
            ("minecraft:swords".into(), vec!["minecraft:diamond_sword".into()]),
            ("swords".into(), vec!["minecraft:apple".into()]),
        ]);
        items.item_tags = items
            .item_tag_order
            .iter()
            .map(|(tag, members)| (tag.clone(), members.iter().cloned().collect()))
            .collect();
        assert_eq!(items.members("item", "swords"), ["minecraft:apple"]);
        assert_eq!(
            items.members("item", "minecraft:swords"),
            ["minecraft:diamond_sword"]
        );

        // The ability fallback answers bare spellings too, and a tag
        // loaded empty under the bare spelling still suppresses it.
        let mut items = Items::for_tests(HashMap::new());
        assert!(items.contains("item", "#swords", "diamond_sword"));
        assert_eq!(items.members("item", "douses_campfires").len(), 6);
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([("swords".into(), Vec::new())]),
        );
        assert!(items.members("item", "minecraft:swords").is_empty());
        assert!(!items.contains("item", "minecraft:swords", "diamond_sword"));
        // Listed under the canonical name `members`/`contains`
        // answer for, once — never also under the bare spelling.
        let names = items.tag_names("item").unwrap();
        assert_eq!(
            names.iter().filter(|name| *name == "minecraft:swords").count(),
            1
        );
        assert!(!names.iter().any(|name| name == "swords"));
    }

    #[test]
    fn non_canonical_stored_spelling_answers_the_canonical_query() {
        // Symmetric canonicalisation: a tag stored bare (or `#`-spelt)
        // is the same tag the canonical query names, with its real
        // members — not an empty tag and not the ability fallback.
        for stored in ["swords", ":swords", "#swords", "#minecraft:swords"] {
            let mut items = Items::for_tests(HashMap::new());
            items.set_tags(
                TagRegistry::Item,
                HashMap::from([(stored.into(), vec!["example:training_sword".into()])]),
            );
            for spelling in ["minecraft:swords", "swords", "#minecraft:swords"] {
                assert_eq!(
                    items.members("item", spelling),
                    ["example:training_sword"],
                    "stored {stored} queried {spelling}"
                );
                assert!(items.contains("item", spelling, "example:training_sword"));
                assert!(!items.contains("item", spelling, "minecraft:diamond_sword"));
            }
        }
        // Set-only and enchantment registries resolve the same way.
        let mut items = Items::for_tests(HashMap::new());
        items.entity_type_tags = Arc::new(HashMap::from([(
            "undead".into(),
            ["zombie".to_owned()].into_iter().collect(),
        )]));
        assert_eq!(items.members("entity_type", "minecraft:undead"), ["minecraft:zombie"]);
        Arc::make_mut(&mut items.enchantments).tags = HashMap::from([(
            "#curses".into(),
            vec![Arc::from("binding_curse")],
        )]);
        assert!(items.contains("enchantment", "minecraft:curses", "minecraft:binding_curse"));
        // Reverse reads list every held tag once, under the
        // canonical name the queries above answer for.
        assert_eq!(items.tag_names("entity_type").unwrap(), ["minecraft:undead"]);
        assert_eq!(items.tag_names("enchantment").unwrap(), ["minecraft:curses"]);
        items.set_tags(
            TagRegistry::Item,
            HashMap::from([
                ("swords".into(), vec!["minecraft:apple".into()]),
                ("minecraft:swords".into(), vec!["minecraft:diamond_sword".into()]),
                ("#minecraft:axes".into(), vec!["minecraft:diamond_axe".into()]),
            ]),
        );
        let names = items.tag_names("item").unwrap();
        assert_eq!(
            names.iter().filter(|name| *name == "minecraft:swords").count(),
            1
        );
        assert!(names.iter().any(|name| name == "minecraft:axes"));
        assert!(!names.iter().any(|name| name.starts_with('#') || name == "swords"));
    }

    #[test]
    fn damage_type_in_tag_reads_bare_stored_tag_and_member() {
        let mut items = Items::empty();
        Arc::make_mut(&mut items.component_registry).by_registry.insert(
            "minecraft:damage_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: vec!["minecraft:in_fire".into(), "minecraft:lava".into()],
                tags: vec!["minecraft:is_fire".into()],
            },
        );
        Arc::make_mut(&mut items.enchantments).damage_tags = HashMap::from([(
            "is_fire".into(),
            ["in_fire".to_owned()].into_iter().collect(),
        )]);
        let read = |items: &Items, damage: &str, tag: &str| {
            <Items as LootTags>::damage_type_in_tag(items, damage, tag)
        };
        assert_eq!(read(&items, "in_fire", "#minecraft:is_fire"), Some(true));
        assert_eq!(read(&items, "minecraft:lava", "minecraft:is_fire"), Some(false));
        // Unknown damage type / unbound registry stay unavailable.
        assert_eq!(read(&items, "minecraft:fall", "minecraft:is_fire"), None);
        assert_eq!(read(&Items::empty(), "in_fire", "is_fire"), None);

        // A bound registry stored Bedrock-bare (key and ids) still
        // binds: a known type answers instead of reading unavailable,
        // while an unlisted type stays `None`.
        let mut items = Items::empty();
        Arc::make_mut(&mut items.component_registry).by_registry.insert(
            "damage_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: vec!["in_fire".into(), ":lava".into()],
                tags: vec!["is_fire".into()],
            },
        );
        Arc::make_mut(&mut items.enchantments).damage_tags = HashMap::from([(
            "is_fire".into(),
            ["in_fire".to_owned()].into_iter().collect(),
        )]);
        assert_eq!(read(&items, "minecraft:in_fire", "minecraft:is_fire"), Some(true));
        assert_eq!(read(&items, "lava", "is_fire"), Some(false));
        assert_eq!(read(&items, "minecraft:fall", "minecraft:is_fire"), None);

        // The exact bound registry is authoritative: a type it does
        // not list stays unknown (`None`) even when a bare-spelled
        // duplicate entry lists it and the tag holds it — the rescue
        // must not resurrect it past the canonical registry.
        let mut items = Items::empty();
        let registry = Arc::make_mut(&mut items.component_registry);
        registry.by_registry.insert(
            "minecraft:damage_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: vec!["minecraft:lava".into()],
                tags: vec!["minecraft:is_fire".into()],
            },
        );
        registry.by_registry.insert(
            "damage_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: vec!["in_fire".into()],
                tags: vec!["is_fire".into()],
            },
        );
        Arc::make_mut(&mut items.enchantments).damage_tags = HashMap::from([(
            "minecraft:is_fire".into(),
            ["minecraft:in_fire".to_owned()].into_iter().collect(),
        )]);
        assert_eq!(read(&items, "minecraft:in_fire", "minecraft:is_fire"), None);
        assert_eq!(read(&items, "minecraft:lava", "minecraft:is_fire"), Some(false));

        // Alternate spellings are not unioned either: with no exact
        // entry, the bare spelling outranks the empty-namespace one
        // (`lookup`'s fixed order), so a type only the duplicate
        // lists stays unknown instead of being resurrected by it.
        let mut items = Items::empty();
        let registry = Arc::make_mut(&mut items.component_registry);
        registry.by_registry.insert(
            "damage_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: vec!["lava".into()],
                tags: vec!["is_fire".into()],
            },
        );
        registry.by_registry.insert(
            ":damage_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: vec!["in_fire".into()],
                tags: vec!["is_fire".into()],
            },
        );
        Arc::make_mut(&mut items.enchantments).damage_tags = HashMap::from([(
            "minecraft:is_fire".into(),
            ["minecraft:in_fire".to_owned()].into_iter().collect(),
        )]);
        assert_eq!(read(&items, "minecraft:in_fire", "minecraft:is_fire"), None);
        assert_eq!(read(&items, "minecraft:lava", "minecraft:is_fire"), Some(false));
        // The empty-namespace spelling alone still binds.
        Arc::make_mut(&mut items.component_registry)
            .by_registry
            .remove("damage_type");
        assert_eq!(
            read(&items, "minecraft:in_fire", "minecraft:is_fire"),
            Some(true)
        );
        assert_eq!(read(&items, "minecraft:lava", "minecraft:is_fire"), None);
    }

    #[test]
    fn every_stored_spelling_suppresses_the_ability_fallback() {
        // Defined-ness is a lookup, not a scan: every spelling that
        // canonicalises to `minecraft:swords`, stored loaded-empty
        // in the set map alone, must suppress the fallback in all
        // three reads and list the tag exactly once.
        for stored in [
            "minecraft:swords",
            "#minecraft:swords",
            "swords",
            ":swords",
            "#swords",
            "#:swords",
        ] {
            let mut items = Items::empty();
            items.item_tags.insert(stored.into(), Default::default());
            assert!(items.members("item", "minecraft:swords").is_empty(), "{stored}");
            assert!(
                !items.contains("item", "minecraft:swords", "minecraft:diamond_sword"),
                "{stored}"
            );
            assert_eq!(
                items
                    .tag_names("item")
                    .unwrap()
                    .iter()
                    .filter(|name| *name == "minecraft:swords")
                    .count(),
                1,
                "{stored}"
            );
        }
        // Fallback membership is exact: the six 1.21.50 tiers in
        // the `minecraft:` namespace only, in any query spelling.
        let items = Items::empty();
        for id in ["diamond_sword", ":diamond_sword", "minecraft:wooden_sword"] {
            assert!(items.contains("item", "#swords", id), "{id}");
        }
        for id in [
            "example:diamond_sword",
            "minecraft:copper_sword",
            "minecraft:diamond_swords",
            "minecraft:sword",
        ] {
            assert!(!items.contains("item", "minecraft:swords", id), "{id}");
        }
        assert!(!items.contains("item", "minecraft:douses_campfires", "minecraft:copper_shovel"));
        // A stored `#tag` member the loaders did not resolve names
        // no member; a bare/empty-namespace member still does.
        let mut items = Items::empty();
        items.item_tags.insert(
            "test:tools".into(),
            ["#minecraft:swords".to_owned(), ":stick".to_owned()]
                .into_iter()
                .collect(),
        );
        assert!(!items.contains("item", "test:tools", "minecraft:diamond_sword"));
        assert!(items.contains("item", "test:tools", "minecraft:stick"));
    }

    #[test]
    fn set_only_tag_answers_and_ordered_empty_is_not_resurrected() {
        // Horizon reads item/block/fluid membership from the set maps;
        // a tag written only there (both maps are public) must answer
        // all three reads, not vanish behind the empty ordered map.
        let mut items = Items::empty();
        items.item_tags.insert(
            "test:tools".into(),
            ["minecraft:stick".to_owned(), "apple".to_owned()]
                .into_iter()
                .collect(),
        );
        items.block_tags.insert(
            "test:rocks".into(),
            ["minecraft:stone".to_owned()].into_iter().collect(),
        );
        items.fluid_tags.insert(
            "test:wet".into(),
            ["minecraft:water".to_owned()].into_iter().collect(),
        );
        assert_eq!(
            items.members("item", "test:tools"),
            ["minecraft:apple", "minecraft:stick"]
        );
        assert!(items.contains("item", "#test:tools", "stick"));
        assert!(items.contains("block", "test:rocks", "minecraft:stone"));
        assert_eq!(items.members("fluid", "test:wet"), ["minecraft:water"]);
        assert!(items
            .tag_names("item")
            .unwrap()
            .iter()
            .any(|name| name == "test:tools"));

        // A set-only loaded-empty ability tag suppresses the fallback,
        // and an ordered loaded-empty tag is never resurrected from a
        // stale set entry.
        items.item_tags.insert(
            "swords".into(),
            ["minecraft:diamond_sword".to_owned()].into_iter().collect(),
        );
        items
            .item_tag_order
            .insert("minecraft:swords".into(), Vec::new());
        assert!(items.members("item", "minecraft:swords").is_empty());
        assert!(!items.contains("item", "minecraft:swords", "minecraft:diamond_sword"));
        let mut items = Items::empty();
        items.item_tags.insert("swords".into(), Default::default());
        assert!(items.members("item", "minecraft:swords").is_empty());
        assert!(!items.contains("item", "minecraft:swords", "diamond_sword"));
        assert_eq!(
            items
                .tag_names("item")
                .unwrap()
                .iter()
                .filter(|name| *name == "minecraft:swords")
                .count(),
            1
        );
    }

    #[test]
    fn alternate_spelling_precedence_is_the_fixed_order() {
        // Several spellings of one tag stored at once (direct field
        // writes; `set_tags`/loaders canonicalise): the canonical
        // query answers from the highest-ranked spelling present --
        // `#canonical`, then bare, `:path`, `#path`, `#:path` --
        // never from whichever the map iterates first.
        let mut items = Items::empty();
        for (stored, member) in [
            ("#:tools", "minecraft:apple"),
            ("#tools", "minecraft:stick"),
            (":tools", "minecraft:stone"),
            ("tools", "minecraft:dirt"),
        ] {
            items
                .item_tag_order
                .insert(stored.into(), vec![member.into()]);
        }
        assert_eq!(items.members("item", "minecraft:tools"), ["minecraft:dirt"]);
        items.item_tag_order.remove("tools");
        assert_eq!(items.members("item", "minecraft:tools"), ["minecraft:stone"]);
        items.item_tag_order.remove(":tools");
        assert_eq!(items.members("item", "minecraft:tools"), ["minecraft:stick"]);
        items.item_tag_order.remove("#tools");
        assert_eq!(items.members("item", "minecraft:tools"), ["minecraft:apple"]);
        // `#canonical` outranks every default-namespace spelling.
        items.item_tag_order.insert(
            "#minecraft:tools".into(),
            vec!["minecraft:iron_ingot".into()],
        );
        items
            .item_tag_order
            .insert("tools".into(), vec!["minecraft:dirt".into()]);
        assert_eq!(
            items.members("item", "minecraft:tools"),
            ["minecraft:iron_ingot"]
        );
        // A foreign namespace has only the `#canonical` alternate:
        // the bare default-namespace spelling is a different tag.
        let mut items = Items::empty();
        items
            .item_tag_order
            .insert("tools".into(), vec!["minecraft:dirt".into()]);
        items
            .item_tag_order
            .insert("#example:tools".into(), vec!["example:widget".into()]);
        assert_eq!(items.members("item", "example:tools"), ["example:widget"]);
        assert!(items.contains("item", "example:tools", "example:widget"));
        assert!(!items.contains("item", "example:tools", "minecraft:dirt"));
    }

    #[test]
    fn empty_path_mints_no_minecraft_id() {
        // Java `parse("")` is `minecraft:`, but no Bedrock registry
        // id/tag has an empty path: `""` must not cross-match a
        // stored `minecraft:` key, a stored `""` member must not
        // surface as `minecraft:`, and `tag_names` must not list a
        // name `members`/`contains` refuse.
        let mut items = Items::empty();
        items.item_tag_order.insert(
            "minecraft:".into(),
            vec!["minecraft:apple".into()],
        );
        assert!(items.members("item", "").is_empty());
        assert!(!items.contains("item", "", "minecraft:apple"));
        assert!(!items.contains("item", "#", "minecraft:apple"));
        // The exact stored key still answers under its own spelling.
        assert_eq!(items.members("item", "minecraft:"), ["minecraft:apple"]);

        let mut items = Items::empty();
        items.item_tags.insert(
            "test:tools".into(),
            ["".to_owned(), "minecraft:stick".to_owned()]
                .into_iter()
                .collect(),
        );
        items
            .item_tags
            .insert("".into(), ["minecraft:apple".to_owned()].into_iter().collect());
        assert_eq!(items.members("item", "test:tools"), ["", "minecraft:stick"]);
        assert!(!items.contains("item", "test:tools", ""));
        assert!(!items.contains("item", "test:tools", "minecraft:"));
        assert!(items.contains("item", "test:tools", "stick"));
        let names = items.tag_names("item").unwrap();
        assert!(!names.iter().any(|name| name == "minecraft:"));
        // Every listed name is one `members` answers for (the exact
        // stored `""` included), per the trait contract.
        for name in &names {
            assert!(
                !items.members("item", name).is_empty()
                    || name == "minecraft:swords"
                    || name == "minecraft:douses_campfires",
                "{name}"
            );
        }
        // An empty damage type is unknown, never `minecraft:`.
        assert_eq!(
            <Items as LootTags>::damage_type_in_tag(&items, "", "minecraft:is_fire"),
            None
        );
    }

    #[test]
    fn entity_tag_defined_only_in_enchantments_answers() {
        // `enchantments.entity_tags` is seeded/loaded separately
        // from `entity_type_tags`: a tag only there (the Smite/Bane
        // shape) must answer all three reads, in any spelling.
        let mut items = Items::empty();
        Arc::make_mut(&mut items.enchantments).entity_tags = HashMap::from([(
            "sensitive_to_smite".into(),
            ["zombie".to_owned(), "minecraft:husk".to_owned()]
                .into_iter()
                .collect(),
        )]);
        assert_eq!(
            items.members("entity_type", "minecraft:sensitive_to_smite"),
            ["minecraft:husk", "minecraft:zombie"]
        );
        assert!(items.contains("entity_type", "#sensitive_to_smite", "zombie"));
        assert!(!items.contains("entity_type", "minecraft:sensitive_to_smite", "minecraft:pig"));
        assert_eq!(
            items.tag_names("entity_type").unwrap(),
            ["minecraft:sensitive_to_smite"]
        );
        // A primary definition wins, even loaded empty: the
        // enchantment copy must not resurrect it.
        items.entity_type_tags = Arc::new(HashMap::from([(
            "minecraft:sensitive_to_smite".into(),
            Default::default(),
        )]));
        assert!(items
            .members("entity_type", "minecraft:sensitive_to_smite")
            .is_empty());
        assert!(!items.contains("entity_type", "minecraft:sensitive_to_smite", "zombie"));
        // Listed once despite both owners defining it.
        assert_eq!(items.tag_names("entity_type").unwrap().len(), 1);
    }

    #[test]
    fn every_query_spelling_reads_every_stored_spelling_the_same() {
        // One canonicalisation per read is lent to every map lookup
        // and the fallback, and `tag_names` reads defined-ness off
        // its collected canonical names: pin that no spelling
        // combination changes its answer -- stored x query, ordered
        // map and set map alike.
        let spellings = [
            "minecraft:tools",
            "#minecraft:tools",
            "tools",
            ":tools",
            "#tools",
            "#:tools",
        ];
        for stored in spellings {
            for set_only in [false, true] {
                let mut items = Items::empty();
                if set_only {
                    items.item_tags.insert(
                        stored.into(),
                        ["minecraft:stick".to_owned()].into_iter().collect(),
                    );
                } else {
                    items
                        .item_tag_order
                        .insert(stored.into(), vec!["minecraft:stick".into()]);
                }
                for query in spellings {
                    assert_eq!(
                        items.members("item", query),
                        ["minecraft:stick"],
                        "stored {stored} set_only {set_only} query {query}"
                    );
                    assert!(
                        items.contains("item", query, "stick"),
                        "stored {stored} set_only {set_only} query {query}"
                    );
                    assert!(
                        !items.contains("item", query, "minecraft:apple"),
                        "stored {stored} set_only {set_only} query {query}"
                    );
                }
            }
        }
        // A definition in the ordered map alone, under the
        // least-canonical spelling, suppresses the fallback and
        // lists once; the ability tag defined nowhere is still
        // listed and still answers from the fallback.
        let mut items = Items::empty();
        items.item_tag_order.insert("#:swords".into(), Vec::new());
        let names = items.tag_names("item").unwrap();
        assert_eq!(
            names.iter().filter(|name| *name == "minecraft:swords").count(),
            1
        );
        assert_eq!(
            names
                .iter()
                .filter(|name| *name == "minecraft:douses_campfires")
                .count(),
            1
        );
        assert!(items.members("item", "minecraft:swords").is_empty());
        assert_eq!(items.members("item", "minecraft:douses_campfires").len(), 6);
    }

    #[test]
    fn large_tag_members_dedup_past_the_set_threshold_in_order() {
        // Past 128 members dedup switches from the linear scan to
        // a set: first-occurrence order must survive the switch,
        // and duplicates after it -- canonical or bare spelling --
        // must still drop while a genuinely new member still lands.
        let mut stored: Vec<String> =
            (0..200).map(|i| format!("minecraft:item_{i}")).collect();
        stored.push("item_0".into());
        stored.push("minecraft:item_199".into());
        stored.push("minecraft:item_200".into());
        stored.push(":item_200".into());
        let mut items = Items::empty();
        items.item_tag_order.insert("test:big".into(), stored);
        let expected: Vec<String> =
            (0..=200).map(|i| format!("minecraft:item_{i}")).collect();
        assert_eq!(items.members("item", "test:big"), expected);
    }

    #[test]
    fn tag_names_lists_each_tag_once_across_every_owner_map() {
        // Borrowed-key collection must not change the listing: the
        // same tag under different spellings in the ordered and set
        // maps (and, for entity_type, the enchantment copy) is one
        // listed canonical name, an invalid key is kept as written,
        // and the ability tags are listed exactly once, all sorted.
        let mut items = Items::empty();
        for stored in ["tools", "#minecraft:axes", "not a tag!"] {
            items.item_tag_order.insert(stored.into(), Vec::new());
        }
        for stored in ["minecraft:tools", ":axes", "example:widget"] {
            items.item_tags.insert(stored.into(), Default::default());
        }
        assert_eq!(
            items.tag_names("item").unwrap(),
            [
                "example:widget",
                "minecraft:axes",
                "minecraft:douses_campfires",
                "minecraft:swords",
                "minecraft:tools",
                "not a tag!",
            ]
        );
        let enchantments = Arc::make_mut(&mut items.enchantments);
        for stored in ["#curses", "minecraft:curses", "example:hex"] {
            enchantments.tags.insert(stored.into(), Vec::new());
        }
        enchantments.entity_tags = HashMap::from([
            ("minecraft:undead".into(), Default::default()),
            ("#arthropod".into(), Default::default()),
        ]);
        assert_eq!(
            items.tag_names("enchantment").unwrap(),
            ["example:hex", "minecraft:curses"]
        );
        items.entity_type_tags = Arc::new(HashMap::from([(
            "undead".into(),
            Default::default(),
        )]));
        assert_eq!(
            items.tag_names("entity_type").unwrap(),
            ["minecraft:arthropod", "minecraft:undead"]
        );
    }

    #[test]
    fn holds_matches_only_the_three_spellings_of_a_canonical_id() {
        // `holds` compares spellings instead of parsing every
        // member: pin the equivalence, including a slash path and
        // members parsing would refuse outright.
        for member in ["minecraft:stick", "stick", ":stick"] {
            assert!(holds([member].into_iter(), "minecraft:stick"), "{member}");
        }
        for member in ["blocks/stick", ":blocks/stick", "minecraft:blocks/stick"] {
            assert!(
                holds([member].into_iter(), "minecraft:blocks/stick"),
                "{member}"
            );
        }
        // Bare/empty-namespace spellings are `minecraft:` only: they
        // never name a foreign-namespace id, and a foreign member
        // never names the default-namespace one.
        assert!(holds(["example:stick"].into_iter(), "example:stick"));
        for member in ["stick", ":stick", "minecraft:stick"] {
            assert!(!holds([member].into_iter(), "example:stick"), "{member}");
        }
        assert!(!holds(["example:stick"].into_iter(), "minecraft:stick"));
        // Invalid or merely similar members name nothing.
        for member in [
            "#minecraft:stick",
            "..:stick",
            "minecraft/:stick",
            "minecraft:stick:extra",
            "minecraft:sticks",
            "stick ",
            "",
        ] {
            assert!(!holds([member].into_iter(), "minecraft:stick"), "{member}");
        }
    }
}

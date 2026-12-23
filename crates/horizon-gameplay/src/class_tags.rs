//! Class membership derived from the first state of each registered block.
//!
//! Bedrock status (live in code, not phone-proven): the Bedrock
//! production recipe path consumes this module. `src/crafting.rs`
//! (`horizon_ingredient`, the tag-expansion owner behind
//! `ingredient_matches`, the grid matcher and the recipe-book
//! planner) expresses its class-based ingredient families
//! (wooden slabs, logs, sand) as `horizon:class/...` ingredient
//! descriptors and expands them through a tag map built once
//! by [`add_memberships`] from the Bedrock wood/sand family
//! blocks with their Java class chains ([`expand_class_ingredient`],
//! which is also the single owner of the class-reference check:
//! `None` when a descriptor names no real class tag). The
//! standalone `refers_to_class` predicate is
//! compile-demoted (test-only): its only
//! production use was a `debug_assert!` in the caller, with no
//! release output effect, and keeping it public duplicated
//! the check `expand_class_ingredient` already decides.
//! Compile-enforced surface: `expand_class_ingredient` and
//! `add_memberships` are the only `pub` items in this module,
//! and each has a production caller in `src/crafting.rs`
//! (the root crate, so neither can be demoted to `pub(crate)`);
//! every other helper is private or `#[cfg(test)]`-only, so
//! no vendored-only surface remains reachable from outside.
//! The three hand-written expansion lists that duplicated that
//! membership derivation in `crafting.rs` are deleted; this
//! module is the single owner. Harmonization limit, stated
//! plainly: the full Java block registry (`block-behaviours.json`)
//! is not in this tree, so the caller's registered states are the
//! family blocks the Bedrock recipe table actually uses, not
//! every block of each class (stone slabs, for instance, are not
//! registered, because the vanilla ingredient is `#wooden_slabs`).
//! Members and exact-item alternatives must be canonical
//! namespaced Bedrock ids (`minecraft:oak_slab`): unqualified,
//! uppercase, state-suffixed (`[type=double]`), or reserved
//! `horizon:`-namespace ids are malformed here and are never
//! stored or expanded, because they cannot match a canonical
//! stack name. Exact-item alternatives are kept only from the
//! same ingredient slot as a class tag (a bare alternative
//! array, or one `items` list), and so are non-class tag
//! alternatives (`#minecraft:planks` beside a class tag),
//! expanded through the same tag map: dropping either would
//! narrow the recipe. Separate slots -- shapeless
//! `ingredients` entries, shaped `key` symbols, smithing
//! template/base/addition, brewing input/reagent -- are
//! distinct consumed items, so an exact item in another slot
//! must not widen this slot's expansion. A descriptor object
//! likewise names exactly one of `item` / `tag` / `items` and
//! carries no slot-container keys: a hybrid object
//! (`{"item": ..., "tag": "horizon:class/..."}`) is malformed
//! and must not widen a slot either -- the exact item wins
//! (Java's old ingredient codec precedence) and the class tag
//! is ignored, a `tag` + `items` hybrid names no class at all,
//! and container keys beside a descriptor key are not slots.
//! Slot-container keys and the `ingredient` wrapper likewise
//! belong only at a recipe fragment's top level: nested inside
//! a slot or an alternatives array they are malformed and
//! neither name a class nor widen that slot.
//! Build/test/supervisor confirmation and EXBY's phone test are
//! still owed before this counts as PASS.
use horizon_world::level::classes::{Class, resolve_java_chain};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Nested recipe ingredients can reference a generated class tag:
/// both the `#horizon:class/leaves` string form and the
/// `{"tag": "horizon:class/leaves"}` object form are recognised.
/// Only a tag naming a real registered class counts:
/// `horizon:class/not_a_class` is forged, not an empty class
/// (see `Class::from_tag`). There is no caller-supplied prefix:
/// the generated namespace is the only one this module expands,
/// and a syntactic fallback for other namespaces was dead
/// production surface reachable only from tests.
fn is_class_tag_id(id: &str) -> bool {
    Class::from_tag(id).is_some()
}

#[cfg(test)]
fn refers_to_class(value: &Value) -> bool {
    !referenced_class_tags(value).is_empty()
}

/// Every class tag id a recipe fragment's ingredients reference,
/// in first-seen order, each once. Same recognition rules as
/// [`refers_to_class`]: only ingredient positions count.
#[cfg(test)]
fn referenced_class_tags(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut items = Vec::new();
    let mut other_tags = Vec::new();
    refers_inner(value, &mut out, &mut items, &mut other_tags, true);
    out.into_iter().map(str::to_owned).collect()
}

/// Expand a recipe fragment's class-tag ingredients through a tag
/// map built by [`add_memberships`]: the sorted union of the
/// referenced class tags' members and any exact-item or
/// non-class tag alternatives named beside them in the same
/// ingredient slot (a bare array is a set of alternatives, so
/// `[{"item": "minecraft:stone"}, "#horizon:class/slab"]`
/// accepts stone as well as every slab, and
/// `["#minecraft:planks", "#horizon:class/slab"]` accepts every
/// plank in the map as well -- dropping either alternative
/// would narrow the recipe; but shapeless `ingredients`
/// entries, shaped `key` symbols and smithing/brewing slots
/// are separate consumed items, so an exact item or non-class
/// tag in a slot naming no class tag is not swept in).
/// `None` when the fragment references no real class tag (the
/// caller keeps its exact-item ingredient; a forged
/// `horizon:class/not_a_class` is no reference at all); a real
/// class with no registered members and no alternative
/// expands to an empty list, never to a guessed item. Forged or
/// malformed members already sitting in the map under a real
/// class tag are dropped, never expanded, and a reserved
/// `horizon:` tag alternative beside a class tag is likewise
/// never expanded from the map: only canonical non-`horizon:`
/// tag ids name a real alternative tag.
pub fn expand_class_ingredient(
    value: &Value,
    tags: &HashMap<String, HashSet<String>>,
) -> Option<Vec<String>> {
    let mut referenced = Vec::new();
    let mut members = Vec::new();
    let mut other_tags = Vec::new();
    refers_inner(value, &mut referenced, &mut members, &mut other_tags, true);
    if referenced.is_empty() {
        return None;
    }
    // Sort and deduplicate borrowed ids first, cloning each
    // surviving member once: a member named by several tags
    // (a class tag and a non-class tag alternative) or repeated
    // as an exact-item alternative was previously cloned once
    // per occurrence before the sort/dedup discarded the copies.
    // The referenced tag ids and exact-item alternatives are
    // likewise borrowed from `value` (see `refers_inner`), so
    // collecting them allocates no `String` per occurrence
    // either; only the final surviving ids are owned.
    // One pass over the referenced tags, reserving each set's
    // size as it is reached (`reserve` grows amortized, so the
    // copies stay linear in the expansion): collecting the sets
    // into their own `Vec` first allocated once per expansion
    // -- the production descriptor references exactly one class
    // tag -- only to walk that `Vec` again for the capacity sum
    // and the members. The exact-item alternatives are appended
    // after the set members; the sort below makes the order
    // they are collected in unobservable.
    let mut all: Vec<&str> = Vec::new();
    let mut nonempty_sets = 0usize;
    for tag in referenced.iter().chain(other_tags.iter()) {
        if let Some(set) = tags.get(*tag) {
            if !set.is_empty() {
                nonempty_sets += 1;
            }
            all.reserve(set.len());
            all.extend(
                set.iter()
                    .filter(|member| is_canonical_item_id(member))
                    .map(String::as_str),
            );
        }
    }
    if !members.is_empty() {
        all.reserve(members.len());
        all.extend(members.iter().copied());
    }
    all.sort_unstable();
    // Deduplicate only when duplicates are possible: members of
    // a single set are already unique (a `HashSet` yields each
    // id once, and the canonical filter only removes ids), so
    // with at most one non-empty contributing set and no
    // exact-item alternatives -- the production descriptor's
    // single class tag -- the dedup scan was `n - 1` adjacent
    // string comparisons that could never remove anything
    // (counted on a local `rustc -O` harness: exactly `n - 1`
    // comparisons at 11/256/4096 members, output unchanged).
    // Overlapping sets or exact alternatives can still repeat
    // an id, so those keep the dedup.
    if nonempty_sets > 1 || !members.is_empty() {
        all.dedup();
    }
    Some(all.into_iter().map(str::to_owned).collect())
}

/// Bytes allowed in a canonical id's path (`[a-z0-9_./-]`); the
/// namespace allows the same set minus `/`. A lookup table, not
/// per-byte range/`matches!` checks: this predicate runs on every
/// member of every referenced tag on every
/// [`expand_class_ingredient`] call, and the table form measured
/// consistently faster than the branchy form on the same inputs
/// (interleaved local micro-benchmark, identical results).
const CANONICAL_PATH_BYTE: [bool; 256] = {
    let mut table = [false; 256];
    let mut byte = 0usize;
    while byte < 256 {
        let b = byte as u8;
        table[byte] = (b >= b'a' && b <= b'z')
            || (b >= b'0' && b <= b'9')
            || b == b'_'
            || b == b'-'
            || b == b'.'
            || b == b'/';
        byte += 1;
    }
    table
};

/// A canonical namespaced Bedrock item/block id
/// (`minecraft:oak_slab`): lowercase namespace and path, no
/// state suffix, and never in the reserved `horizon:` namespace.
/// Anything else (unqualified, uppercase, whitespace-padded,
/// `minecraft:oak_slab[type=double]`, `horizon:class/slab`,
/// `horizon:slab`)
/// stored verbatim would never match the canonical stack names
/// the production matcher compares against, so it is malformed
/// input here, not a member or an exact-item alternative.
fn is_canonical_item_id(id: &str) -> bool {
    // Fast path for the namespace every production member and
    // alternative carries: `minecraft` is canonical and not the
    // reserved namespace, so only the path rules below remain.
    // The general form first scanned for the `:` and then
    // re-validated those nine known-good namespace bytes one by
    // one; this predicate runs on every member of every
    // referenced tag on every expansion, and the prefix form
    // measured ~3x faster than the general form on
    // production-like `minecraft:` ids (local `rustc -O`
    // micro-benchmark, both orders, identical results over
    // generated namespace/path combinations). A second `:` in
    // the path is still rejected below: it is not a canonical
    // path byte.
    let path = match id.strip_prefix("minecraft:") {
        Some(path) => path,
        None => {
            let Some((namespace, path)) = id.split_once(':') else {
                return false;
            };
            // The whole `horizon:` namespace is reserved for
            // generated ids (class tags and kin); no Bedrock
            // stack carries it.
            if namespace == "horizon"
                || namespace.is_empty()
                || matches!(namespace, "." | "..")
                || !namespace
                    .bytes()
                    .all(|b| CANONICAL_PATH_BYTE[b as usize] && b != b'/')
            {
                return false;
            }
            path
        }
    };
    // One pass over the path: byte validity and the segment
    // rules together. The previous form scanned the path once
    // for bytes and again through `split('/')` for segments;
    // this predicate runs on every member of every referenced
    // tag on every expansion, so the second scan was pure
    // repeat work. A segment is malformed when it is empty or
    // a dot segment (`.` / `..`): length at most two and all
    // dots, which the empty segment satisfies vacuously.
    let bytes = path.as_bytes();
    let mut segment_start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'/' {
            let segment = &bytes[segment_start..i];
            if segment.len() <= 2 && segment.iter().all(|&c| c == b'.') {
                return false;
            }
            segment_start = i + 1;
        } else if !CANONICAL_PATH_BYTE[b as usize] {
            return false;
        }
    }
    let segment = &bytes[segment_start..];
    !(segment.len() <= 2 && segment.iter().all(|&c| c == b'.'))
}

/// An exact-item alternative in an ingredient position: a
/// canonical item id, never a `#tag` reference or a malformed
/// id (see [`is_canonical_item_id`]). Duplicates are kept here:
/// the only consumer that surfaces exact items,
/// [`expand_class_ingredient`], sorts and deduplicates its
/// result, so a linear duplicate scan per alternative (quadratic
/// on a long alternatives list) bought nothing. The id is
/// borrowed from the fragment being scanned: cloning it here
/// allocated once per occurrence, including duplicates and
/// alternatives in a slot that turns out to name no class tag
/// and is discarded whole by [`collect_slot`].
fn push_item<'a>(items: &mut Vec<&'a str>, id: &'a str) {
    if is_canonical_item_id(id) {
        items.push(id);
    }
}

/// A tag reference in an ingredient position: a real class tag
/// goes to `out`; any other canonical tag id is a non-class
/// tag alternative, kept in `other_tags` so
/// [`expand_class_ingredient`] can union its members from the
/// tag map when it sits beside a class tag in the same slot
/// (dropping it would narrow the recipe, exactly as dropping
/// an exact-item alternative would). The canonical check
/// excludes the whole reserved `horizon:` namespace, so a
/// forged `horizon:class/not_a_class` or `horizon:leaves`
/// alternative is never expanded from a stale map entry, and
/// a malformed tag id names no alternative at all. Returns
/// whether `id` named a real class, even when that class was
/// already in `out`: [`collect_slot`] scopes a slot by whether
/// the slot itself referenced a class, and a repeated class
/// tag in a later slot still keeps that slot's alternatives.
fn push_tag_reference<'a>(
    out: &mut Vec<&'a str>,
    other_tags: &mut Vec<&'a str>,
    id: &'a str,
) -> bool {
    if is_class_tag_id(id) {
        push_unique(out, id);
        true
    } else {
        if is_canonical_item_id(id) {
            push_unique(other_tags, id);
        }
        false
    }
}

/// Collect class tags, exact-item alternatives and non-class
/// tag alternatives from one ingredient position. `value` here
/// is a single slot (or, at the top, a whole fragment): a bare
/// array is that slot's set of alternatives. Container keys
/// name further slots, each scoped by [`collect_slot`], so
/// exact items and non-class tags from a slot naming no class
/// tag never widen another slot's expansion. Container keys
/// and the `ingredient` wrapper are fragment structure,
/// recognised only when `fragment` is set (the top-level call):
/// nested inside a slot or an alternatives array they are
/// malformed, so they neither name a class nor widen the slot
/// -- recursing into them as further slots did both. Returns
/// whether this position itself referenced a real class tag
/// (a repeat of an already-collected class counts), which is
/// what [`collect_slot`] scopes a slot's alternatives by.
fn refers_inner<'a>(
    value: &'a Value,
    out: &mut Vec<&'a str>,
    items: &mut Vec<&'a str>,
    other_tags: &mut Vec<&'a str>,
    fragment: bool,
) -> bool {
    match value {
        // A bare string is a tag reference only in "#tag" form; without
        // the '#' it is an exact item id, even if it spells a class
        // tag. Strip at most one '#': "##horizon:class/…" is malformed
        // and is neither a class reference nor an exact item.
        Value::String(text) => match text.strip_prefix('#') {
            Some(id) => push_tag_reference(out, other_tags, id),
            None => {
                push_item(items, text);
                false
            }
        },
        Value::Array(values) => {
            // An alternatives array holds strings/descriptors
            // only: a nested array is malformed (the same rule
            // the `items` list already enforces), so it neither
            // names a class nor widens this slot with an exact
            // item -- recursing into it did both. (A shapeless
            // entry's alternatives array is one level, reached
            // via `collect_slot`, not nested in another array.)
            let mut found_class = false;
            for v in values.iter().filter(|v| !v.is_array()) {
                found_class |= refers_inner(v, out, items, other_tags, false);
            }
            found_class
        }
        Value::Object(entries) => {
            // A descriptor object names exactly one of
            // `item` / `tag` / `items` and carries no
            // slot-container keys; a recipe fragment carries
            // container keys and no descriptor key. A hybrid
            // object is malformed and must not widen a slot:
            // the exact item wins over a sibling class tag
            // (Java's old ingredient codec precedence), a
            // `tag` + `items` hybrid names no class, and
            // container keys beside a descriptor key are
            // ignored rather than read as further slots.
            // One scan over the keys decides every flag below.
            // The previous form probed the map once per flag
            // (`item` / `tag` / `items`, then `ingredient`, then
            // a key scan for a container sibling): on the
            // one-key descriptor objects that dominate ingredient
            // positions that was several map lookups to learn
            // what the single key already said, and the sibling
            // scan repeated the container-key compares the
            // iteration below performs anyway. Container keys
            // (`key` aside) are only recorded at fragment
            // level, the only level whose `ingredient` wrapper
            // they can scope (see below).
            let mut has_item = false;
            let mut has_tag = false;
            let mut has_items = false;
            let mut has_ingredient = false;
            let mut has_container = false;
            for key in entries.keys() {
                match key.as_str() {
                    "item" => has_item = true,
                    "tag" => has_tag = true,
                    "items" => has_items = true,
                    "ingredient" => has_ingredient = true,
                    "key" => has_container = true,
                    // Separate-slot container keys: smithing
                    // template/base/addition, transmute
                    // input/material (Java
                    // `minecraft:crafting_transmute`), brewing
                    // input/reagent (Bedrock
                    // `recipe_brewing_container` /
                    // `recipe_brewing_mix`), and shapeless
                    // `ingredients` (listed here only so a
                    // sibling `ingredient` wrapper is scoped as
                    // its own slot; its value is handled by its
                    // own arm below, never the generic one).
                    // Match arms, not a linear `contains` over a
                    // key list: that scan ran here and again in
                    // the loop below for every fragment key,
                    // metadata included -- up to fourteen string
                    // compares per key to learn what one match
                    // dispatch says (local `rustc -O` harness,
                    // both orders, identical flags over
                    // descriptor, shaped, smithing, transmute,
                    // brewing and metadata-heavy fragments: the
                    // match form was faster in aggregate).
                    "ingredients" | "template" | "base" | "addition" | "input"
                    | "material" | "reagent"
                        if fragment =>
                    {
                        has_container = true;
                    }
                    _ => {}
                }
            }
            let is_descriptor = has_item || has_tag || has_items;
            // Separate-slot container keys beside an `ingredient`
            // wrapper make that wrapper its own consumed slot, not
            // an alternative of the enclosing one (see below).
            let has_container_sibling =
                fragment && !is_descriptor && has_ingredient && has_container;
            let mut found_class = false;
            for (key, entry) in entries {
                // `|=` always evaluates the arm: every key is
                // still visited, only the verdict accumulates.
                found_class |= match (key.as_str(), entry) {
                    // Only the "tag" key names a tag; {"item": "horizon:class/…"}
                    // is an item reference and must not match as a class.
                    ("tag", Value::String(id)) if !has_item && !has_items => {
                        let id = id.strip_prefix('#').unwrap_or(id);
                        push_tag_reference(out, other_tags, id)
                    }
                    ("tag", _) => false,
                    // Exact-item alternative beside a class tag in the
                    // same slot; a "#…" value here is malformed,
                    // not an item (push_item rejects it).
                    ("item", Value::String(id)) => {
                        push_item(items, id);
                        false
                    }
                    ("item", _) => false,
                    // Shaped-recipe key: each symbol maps to its own
                    // slot, in any ingredient form, including the
                    // bare "#tag" string form.
                    ("key", Value::Object(symbols)) if fragment && !is_descriptor => {
                        let mut found = false;
                        for ingredient in symbols.values() {
                            found |= collect_slot(ingredient, out, items, other_tags);
                        }
                        found
                    }
                    ("key", _) => false,
                    // Shapeless ingredients: each entry is its own
                    // consumed slot (an entry may itself be an
                    // alternative array), never one shared list.
                    ("ingredients", Value::Array(slots)) if fragment && !is_descriptor => {
                        let mut found = false;
                        for slot in slots {
                            found |= collect_slot(slot, out, items, other_tags);
                        }
                        found
                    }
                    // Shapeless `ingredients` is a list of slots in
                    // both Java and Bedrock recipes: a non-array
                    // value (a bare "#tag" string, a descriptor
                    // object) is malformed, so it must neither
                    // name a class nor widen a sibling slot --
                    // falling through to the generic container arm
                    // below did both.
                    ("ingredients", _) => false,
                    // Same-slot wrapper: {"ingredient": "#…"} names
                    // this slot's own alternatives, so its exact
                    // items and non-class tags bubble into the
                    // enclosing slot -- unless sibling container
                    // keys (`key`, `ingredients`, smithing/brewing
                    // slots, …) make this object a multi-slot
                    // fragment, where the wrapper is a separate
                    // consumed slot and its alternatives must not
                    // widen a sibling slot's expansion.
                    ("ingredient", nested) if fragment && !is_descriptor => {
                        if has_container_sibling {
                            collect_slot(nested, out, items, other_tags)
                        } else {
                            refers_inner(nested, out, items, other_tags, false)
                        }
                    }
                    // Modern Java ingredient object form:
                    // {"items": "#tag"} (or a list of item/tag
                    // strings) in place of {"tag": …}; likewise
                    // this slot's own alternatives, but only as
                    // the sole descriptor key (see above). The
                    // value is a string or a list of strings
                    // only: an object or nested-array value
                    // ({"items": {"tag": …}}, {"items":
                    // [{"item": …}]}) is malformed, so it must
                    // neither name a class nor widen this slot
                    // with an exact item -- recursing into it
                    // as a nested ingredient did both.
                    ("items", nested) if !has_item && !has_tag => match nested {
                        Value::String(_) => refers_inner(nested, out, items, other_tags, false),
                        Value::Array(values) => {
                            let mut found = false;
                            for value in values.iter().filter(|v| v.is_string()) {
                                found |= refers_inner(value, out, items, other_tags, false);
                            }
                            found
                        }
                        _ => false,
                    },
                    // Separate-slot containers, each its own consumed
                    // item: smithing template/base/addition, transmute
                    // input/material, brewing input/reagent. Values
                    // under other keys are results/metadata, never
                    // searched.
                    (
                        "template" | "base" | "addition" | "input" | "material" | "reagent",
                        nested,
                    ) if fragment && !is_descriptor => {
                        collect_slot(nested, out, items, other_tags)
                    }
                    _ => false,
                };
            }
            found_class
        }
        _ => false,
    }
}

/// One ingredient slot: its class tags always count, but its
/// exact-item and non-class tag alternatives are kept only
/// when the slot itself references a class tag -- otherwise
/// they are a different consumed item, not an alternative to
/// this expansion. Returns whether the slot referenced a
/// class. The slot is scanned straight into the caller's
/// vectors and its alternatives are truncated back to the
/// checkpoints when it named no class: collecting into three
/// slot-local vectors first allocated per slot (and then
/// re-scanned each collected tag for uniqueness against the
/// caller's vectors, which the scan had already checked
/// against the slot-local ones). Truncation cannot drop an
/// earlier slot's alternative: an id already collected there
/// was not pushed again (`push_unique` for tags; an exact
/// item's earlier copy sits before the checkpoint), and a
/// slot naming no class added no class tag, so `out` needs
/// no checkpoint. A repeated class tag still counts as this
/// slot referencing a class (see [`push_tag_reference`]), so
/// its alternatives are kept even though `out` did not grow.
fn collect_slot<'a>(
    value: &'a Value,
    out: &mut Vec<&'a str>,
    items: &mut Vec<&'a str>,
    other_tags: &mut Vec<&'a str>,
) -> bool {
    let items_checkpoint = items.len();
    let other_tags_checkpoint = other_tags.len();
    let found_class = refers_inner(value, out, items, other_tags, false);
    if !found_class {
        items.truncate(items_checkpoint);
        other_tags.truncate(other_tags_checkpoint);
    }
    found_class
}

fn push_unique<'a>(out: &mut Vec<&'a str>, id: &'a str) {
    if !out.contains(&id) {
        out.push(id);
    }
}

/// Start each class empty, including those with no blocks, then add
/// memberships (Horizon's `add_memberships`, copied first): generated
/// class tags are reserved, so a stale or forged member already in the
/// map under a `horizon:class/...` id must not survive into the
/// expansion -- Horizon's client likewise strips reserved generated
/// tags from datapack input before merging. Non-`horizon:` tags in
/// the map are untouched. State properties cannot change class membership, so
/// visit a block's inheritance chain once.
pub fn add_memberships<'a>(
    tags: &mut HashMap<String, HashSet<String>>,
    states: impl IntoIterator<Item = (&'a str, impl IntoIterator<Item = &'a str>)>,
) {
    // Reserved namespace: drop every pre-existing `horizon:` tag
    // outright, including the `#horizon:class/...` reference form
    // (a generic tag consumer stripping `#` would otherwise merge
    // its forged members back into the reset class) and non-class
    // `horizon:` ids; the real classes are re-created empty just
    // below. Non-`horizon:` tags are untouched.
    tags.retain(|id, _| !id.strip_prefix('#').unwrap_or(id).starts_with("horizon:"));
    // Presize for the class inserts: the retain just removed
    // every `horizon:` key, so exactly `Class::ALL.len()` new
    // keys are coming and a fresh map would otherwise rehash
    // its string keys at each growth step. A map already
    // holding that much spare capacity pays only the check.
    tags.reserve(Class::ALL.len());
    for class in Class::ALL {
        tags.insert(class.tag().to_owned(), HashSet::new());
    }
    // Same presizing for the visited-block set, from the
    // iterator's lower bound (exact for array/vec iterators,
    // zero for filters, never above the real state count):
    // growing from empty rehashed every visited id at each
    // growth step (local `rustc -O` harness, both orders,
    // identical membership: ~3x slower at 32 ids, ~9x at 256).
    let states = states.into_iter();
    let mut seen = HashSet::with_capacity(states.size_hint().0);
    for (block, chain) in states {
        // A non-canonical block id (blank, padded, unqualified,
        // uppercase, state-suffixed, a reserved class tag) is
        // malformed input, not a member of every class in its
        // chain: stored verbatim it would never match a canonical
        // ingredient name, and it must not burn the block's one
        // visit ahead of a later valid state.
        if !is_canonical_item_id(block) || !seen.insert(block) {
            continue;
        }
        // Only a chain naming at least one recognised class is a real
        // first state (every registered block's chain ends in Block):
        // an empty/unrecognised chain is malformed data and must not
        // burn the block's one visit, hiding a later valid state, so
        // the visit recorded above is handed back in that case.
        // Recording it with the duplicate check is one hash lookup
        // per block instead of a `contains` plus a later `insert`
        // hashing the same id twice; the hand-back hashes again
        // only on the malformed path.
        let (_, classes, _) = resolve_java_chain(chain);
        if classes.is_empty() {
            seen.remove(block);
            continue;
        }
        for class in classes {
            if let Some(members) = tags.get_mut(class.tag()) {
                members.insert(block.to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refers_to_class_forms() {
        assert!(refers_to_class(&json!("#horizon:class/leaves")));
        assert!(refers_to_class(&json!({"tag": "horizon:class/leaves"})));
        assert!(refers_to_class(
            &json!([{"item": "minecraft:stone"}, "#horizon:class/slab"])
        ));
        assert!(!refers_to_class(&json!("#minecraft:leaves")));
        assert!(!refers_to_class(&json!("##horizon:class/leaves")));
        assert!(!refers_to_class(&json!(42)));
        // Bare item-id form and {"item": …} are not tag references.
        assert!(!refers_to_class(&json!("horizon:class/leaves")));
        assert!(!refers_to_class(&json!({"item": "horizon:class/leaves"})));
        assert!(!refers_to_class(&json!({"item": "#horizon:class/leaves"})));
        assert!(!refers_to_class(&json!({"result": "#horizon:class/leaves"})));
        // Nested ingredient containers are still found.
        assert!(refers_to_class(
            &json!({"ingredient": {"tag": "horizon:class/leaves"}})
        ));
        assert!(refers_to_class(
            &json!({"ingredients": [{"item": "minecraft:stone"}, "#horizon:class/slab"]})
        ));
        // Bare "#tag" string form under ingredient-bearing keys, including
        // shaped-recipe key symbols and smithing slots.
        assert!(refers_to_class(
            &json!({"ingredient": "#horizon:class/leaves"})
        ));
        assert!(refers_to_class(
            &json!({"key": {"X": "#horizon:class/leaves", "Y": {"item": "minecraft:stone"}}})
        ));
        assert!(refers_to_class(
            &json!({"template": "#horizon:class/slab", "base": {"item": "minecraft:stone"}})
        ));
        // Modern Java ingredient object form {"items": "#tag"} / list.
        assert!(refers_to_class(
            &json!({"ingredient": {"items": "#horizon:class/leaves"}})
        ));
        assert!(refers_to_class(
            &json!({"items": ["minecraft:stone", "#horizon:class/slab"]})
        ));
        // Transmute slots are ingredients in both reference forms…
        assert!(refers_to_class(
            &json!({"input": {"tag": "horizon:class/leaves"},
                    "material": {"item": "minecraft:stone"}})
        ));
        assert!(refers_to_class(
            &json!({"input": {"item": "minecraft:stone"},
                    "material": "#horizon:class/slab"})
        ));
        // …but an "input" nested under a result is still a result.
        assert!(!refers_to_class(
            &json!({"result": {"input": {"tag": "horizon:class/leaves"}}})
        ));
        // Bedrock brewing: the reagent is an ingredient too…
        assert!(refers_to_class(
            &json!({"input": "minecraft:potion",
                    "reagent": "#horizon:class/leaves",
                    "output": "minecraft:awkward_potion"})
        ));
        // …but a reagent nested under a result is still a result.
        assert!(!refers_to_class(
            &json!({"result": {"reagent": "#horizon:class/leaves"}})
        ));
        // …but "items" under a non-ingredient key is still not one.
        assert!(!refers_to_class(
            &json!({"result": {"items": "#horizon:class/leaves"}})
        ));
        // A class tag under a non-ingredient key is not a reference, even
        // nested in an object/array (result, components, …).
        assert!(!refers_to_class(
            &json!({"result": {"tag": "horizon:class/leaves"}})
        ));
        assert!(!refers_to_class(
            &json!({"ingredient": {"item": "minecraft:stone"},
                    "result": [{"tag": "horizon:class/leaves"}]})
        ));
        // Malformed remainders do not match.
        assert!(!refers_to_class(&json!("#horizon:class/")));
        assert!(!refers_to_class(&json!("#horizon:class/Leaves")));
        assert!(!refers_to_class(&json!({"tag": 42})));
        // Syntactically fine but naming no registered class: forged,
        // in both reference forms, never an empty class.
        assert!(!refers_to_class(&json!("#horizon:class/not_a_class")));
        assert!(!refers_to_class(
            &json!({"ingredient": {"tag": "horizon:class/slab/extra"}})
        ));
        // Hybrid descriptor objects are malformed and must not
        // widen a slot: the exact item wins over a sibling class
        // tag, a tag+items hybrid names no class, and container
        // keys beside a descriptor key are not further slots.
        assert!(!refers_to_class(
            &json!({"item": "minecraft:stone", "tag": "horizon:class/slab"})
        ));
        assert!(!refers_to_class(
            &json!({"tag": "horizon:class/slab", "items": ["minecraft:stone"]})
        ));
        assert!(!refers_to_class(
            &json!({"item": "minecraft:stone",
                    "ingredients": ["#horizon:class/slab"]})
        ));
        assert!(refers_to_class(
            &json!({"tag": "horizon:class/slab",
                    "ingredient": {"item": "minecraft:stone"}})
        ));
    }

    #[test]
    fn add_memberships_resets_generated_tags_and_is_complete() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        // Reserved generated tag with a stale/forged member: Horizon
        // starts each class empty, so it must not survive. A non-class
        // tag in the same map is untouched.
        tags.insert(
            "horizon:class/leaves".to_owned(),
            ["minecraft:preexisting".to_owned()].into_iter().collect(),
        );
        tags.insert(
            "horizon:class/not_a_class".to_owned(),
            ["minecraft:forged".to_owned()].into_iter().collect(),
        );
        tags.insert(
            "minecraft:leaves".to_owned(),
            ["minecraft:oak_leaves".to_owned()].into_iter().collect(),
        );
        // Reserved-namespace variants of a generated tag: the
        // `#...` reference form and a non-class `horizon:` id.
        // Neither may survive the rebuild with its forged member.
        tags.insert(
            "#horizon:class/leaves".to_owned(),
            ["minecraft:forged".to_owned()].into_iter().collect(),
        );
        tags.insert(
            "horizon:leaves".to_owned(),
            ["minecraft:forged".to_owned()].into_iter().collect(),
        );
        add_memberships(
            &mut tags,
            [
                ("minecraft:oak_leaves", vec!["LeavesBlock", "Block"]),
                // Same block again (another state): chain visited once.
                ("minecraft:oak_leaves", vec!["SlabBlock"]),
                ("minecraft:stone", vec!["Block", "NotAClass"]),
                // Malformed first sighting (no recognised class) does
                // not burn the block's one visit…
                ("minecraft:birch_slab", vec!["NotAClass"]),
                // …so its later valid state still registers.
                ("minecraft:birch_slab", vec!["SlabBlock", "Block"]),
            ],
        );
        // Every class tag exists, even with no members.
        for class in Class::ALL {
            assert!(tags.contains_key(class.tag()), "missing {}", class.tag());
        }
        // Forged generated id naming no class is dropped entirely,
        // as are its reserved-namespace variants.
        assert!(!tags.contains_key("horizon:class/not_a_class"));
        assert!(!tags.contains_key("#horizon:class/leaves"));
        assert!(!tags.contains_key("horizon:leaves"));
        let leaves = &tags["horizon:class/leaves"];
        assert!(!leaves.contains("minecraft:preexisting"));
        assert!(leaves.contains("minecraft:oak_leaves"));
        assert!(tags["minecraft:leaves"].contains("minecraft:oak_leaves"));
        assert!(!tags["horizon:class/slab"].contains("minecraft:oak_leaves"));
        assert!(tags["horizon:class/slab"].contains("minecraft:birch_slab"));
        assert!(tags["horizon:class/block"].contains("minecraft:stone"));
        // A second call rebuilds the generated tags from its own states:
        // members only the first call registered are gone, exactly as
        // Horizon re-derives membership from the registered blocks.
        add_memberships(
            &mut tags,
            [
                ("minecraft:birch_leaves", vec!["LeavesBlock"]),
                ("", vec!["LeavesBlock"]),
                ("  ", vec!["LeavesBlock"]),
                (" minecraft:oak_leaves ", vec!["LeavesBlock"]),
            ],
        );
        assert!(!tags["horizon:class/leaves"].contains(""));
        assert!(!tags["horizon:class/leaves"].contains("  "));
        assert!(!tags["horizon:class/leaves"].contains(" minecraft:oak_leaves "));
        assert!(!tags["horizon:class/leaves"].contains("minecraft:oak_leaves"));
        assert!(tags["horizon:class/leaves"].contains("minecraft:birch_leaves"));
        // The non-class tag still survives the rebuild untouched.
        assert!(tags["minecraft:leaves"].contains("minecraft:oak_leaves"));
    }

    #[test]
    fn expand_class_ingredient_unions_members() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [
                ("minecraft:oak_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:spruce_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:sand", vec!["SandBlock", "ColoredFallingBlock", "FallingBlock", "Block"]),
            ],
        );
        assert_eq!(
            expand_class_ingredient(&json!({"ingredient": {"tag": "horizon:class/slab"}}), &tags),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned()
            ])
        );
        // No class reference: caller keeps its exact ingredient.
        assert_eq!(
            expand_class_ingredient(&json!({"ingredient": {"item": "minecraft:stone"}}), &tags),
            None
        );
        // Exact-item alternatives beside a class tag in the same
        // slot survive the expansion (a bare array is a set of
        // alternatives, not a class-only filter), in every exact
        // form, deduplicated; the result item is never swept in.
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:stone"},
                        "#horizon:class/slab",
                        "minecraft:stone",
                        {"items": ["minecraft:dirt"]}]),
                &tags
            ),
            Some(vec![
                "minecraft:dirt".to_owned(),
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // Separate slots are separate consumed items: shapeless
        // `ingredients` entries, shaped `key` symbols, smithing
        // template/base and brewing input/reagent exact items in
        // a slot naming no class tag must not widen the slab
        // slot's expansion.
        for fragment in [
            json!({"ingredients": [{"item": "minecraft:stone"},
                                   "#horizon:class/slab"],
                   "result": {"item": "minecraft:diamond"}}),
            json!({"key": {"X": "#horizon:class/slab",
                           "Y": {"item": "minecraft:stone"}}}),
            json!({"template": "#horizon:class/slab",
                   "base": {"item": "minecraft:stone"}}),
            json!({"input": "minecraft:potion",
                   "reagent": "#horizon:class/slab"}),
        ] {
            assert_eq!(
                expand_class_ingredient(&fragment, &tags),
                Some(vec![
                    "minecraft:oak_slab".to_owned(),
                    "minecraft:spruce_slab".to_owned()
                ]),
                "{fragment}"
            );
        }
        // But an alternative array inside one shapeless entry is
        // still that entry's alternatives.
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredients": [[{"item": "minecraft:stone"},
                                         "#horizon:class/slab"]]}),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // A malformed "#…" exact item is not an alternative, and
        // membership comes only from registered states: this fixture
        // registers `minecraft:sand` alone, so expansion must not
        // invent `minecraft:red_sand` (the production caller in
        // `src/crafting.rs` registers both sand forms explicitly).
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "#minecraft:stone"}, "#horizon:class/sand"]),
                &tags
            ),
            Some(vec!["minecraft:sand".to_owned()])
        );
        // Referenced but unregistered class: empty, never guessed.
        assert_eq!(
            expand_class_ingredient(&json!("#horizon:class/leaves"), &tags),
            Some(Vec::new())
        );
        // Forged class id: no reference at all, even if a stale map
        // entry under that id somehow exists.
        let mut forged = tags.clone();
        forged.insert(
            "horizon:class/not_a_class".to_owned(),
            ["minecraft:forged".to_owned()].into_iter().collect(),
        );
        assert_eq!(
            expand_class_ingredient(&json!("#horizon:class/not_a_class"), &forged),
            None
        );
        // Hybrid descriptors do not widen: item+tag keeps only
        // the exact item as an alternative beside a real class,
        // tag+items names no class at all, and a container key
        // beside a class tag sweeps no exact item in.
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:stone",
                         "tag": "horizon:class/sand"},
                        "#horizon:class/slab"]),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        assert_eq!(
            expand_class_ingredient(
                &json!({"tag": "horizon:class/slab",
                        "items": ["minecraft:stone"]}),
                &tags
            ),
            None
        );
        assert_eq!(
            expand_class_ingredient(
                &json!({"tag": "horizon:class/slab",
                        "ingredient": {"item": "minecraft:stone"}}),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned()
            ])
        );
        // An `ingredient` wrapper beside separate-slot container
        // keys is its own consumed slot: its exact item must not
        // widen the sibling slot's class expansion (in either
        // container form), while the wrapper alone still names
        // this slot's own alternatives.
        for fragment in [
            json!({"ingredient": {"item": "minecraft:stone"},
                   "base": "#horizon:class/slab"}),
            json!({"ingredient": {"item": "minecraft:stone"},
                   "key": {"X": "#horizon:class/slab"}}),
            json!({"ingredient": {"item": "minecraft:stone"},
                   "ingredients": ["#horizon:class/slab"]}),
        ] {
            assert_eq!(
                expand_class_ingredient(&fragment, &tags),
                Some(vec![
                    "minecraft:oak_slab".to_owned(),
                    "minecraft:spruce_slab".to_owned()
                ]),
                "{fragment}"
            );
        }
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredient": [{"item": "minecraft:stone"},
                                       "#horizon:class/slab"]}),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        assert_eq!(
            referenced_class_tags(
                &json!({"ingredients": ["#horizon:class/slab", {"tag": "horizon:class/sand"}, "#horizon:class/slab"]})
            ),
            vec!["horizon:class/slab".to_owned(), "horizon:class/sand".to_owned()]
        );
    }

    #[test]
    fn only_canonical_bedrock_ids_become_members_or_alternatives() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [
                // Unqualified, uppercase, state-suffixed, reserved
                // class-tag, and empty-path ids are not members…
                ("oak_slab", vec!["SlabBlock", "Block"]),
                ("Minecraft:Oak_Slab", vec!["SlabBlock", "Block"]),
                ("minecraft:oak_slab[type=double]", vec!["SlabBlock", "Block"]),
                ("horizon:class/slab", vec!["SlabBlock", "Block"]),
                ("horizon:slab", vec!["SlabBlock", "Block"]),
                ("minecraft:", vec!["SlabBlock", "Block"]),
                // …and none of them burns the valid registration.
                ("minecraft:oak_slab", vec!["SlabBlock", "Block"]),
            ],
        );
        assert_eq!(
            tags["horizon:class/slab"],
            ["minecraft:oak_slab".to_owned()]
                .into_iter()
                .collect::<HashSet<String>>()
        );
        // Forged/malformed members already in the map under a real
        // class tag, and malformed exact-item alternatives beside
        // it (unqualified, uppercase, a bare class-tag id), never
        // expand; the canonical alternative and member do.
        tags.get_mut("horizon:class/slab").unwrap().extend([
            "bad member".to_owned(),
            "horizon:class/block".to_owned(),
            "spruce_slab".to_owned(),
        ]);
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "stone"},
                        {"item": "Minecraft:Stone"},
                        {"item": "horizon:stone"},
                        "horizon:class/slab",
                        "minecraft:dirt",
                        "#horizon:class/slab"]),
                &tags
            ),
            Some(vec![
                "minecraft:dirt".to_owned(),
                "minecraft:oak_slab".to_owned()
            ])
        );
    }

    #[test]
    fn items_value_must_be_a_string_or_string_list() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [("minecraft:oak_slab", vec!["SlabBlock", "Block"])],
        );
        let slab = Some(vec!["minecraft:oak_slab".to_owned()]);
        // Valid forms still work: a tag string, and a list of
        // item/tag strings.
        assert_eq!(
            expand_class_ingredient(&json!({"items": "#horizon:class/slab"}), &tags),
            slab.clone()
        );
        assert_eq!(
            expand_class_ingredient(
                &json!({"items": ["minecraft:stone", "#horizon:class/slab"]}),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // An object value is malformed: it names no class…
        assert_eq!(
            expand_class_ingredient(
                &json!({"items": {"tag": "horizon:class/slab"}}),
                &tags
            ),
            None
        );
        assert!(!refers_to_class(
            &json!({"items": {"ingredient": "#horizon:class/slab"}})
        ));
        // …and an exact item inside an object or nested-array
        // value does not widen a sibling class tag's slot.
        for fragment in [
            json!([{"items": {"item": "minecraft:stone"}},
                   "#horizon:class/slab"]),
            json!([{"items": [{"item": "minecraft:stone"}]},
                   "#horizon:class/slab"]),
            json!([{"items": [["minecraft:stone"]]},
                   "#horizon:class/slab"]),
        ] {
            assert_eq!(expand_class_ingredient(&fragment, &tags), slab.clone(), "{fragment}");
        }
    }

    #[test]
    fn nested_alternative_arrays_are_malformed() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [("minecraft:oak_slab", vec!["SlabBlock", "Block"])],
        );
        let slab = Some(vec!["minecraft:oak_slab".to_owned()]);
        // Valid one-level alternatives still work, bare and as a
        // shapeless entry.
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:stone"}, "#horizon:class/slab"]),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredients": [[{"item": "minecraft:stone"},
                                         "#horizon:class/slab"]]}),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // A nested array neither widens the slot with its exact
        // item nor names a class, in any wrapping position.
        for fragment in [
            json!([[{"item": "minecraft:stone"}], "#horizon:class/slab"]),
            json!([["minecraft:stone"], "#horizon:class/slab"]),
        ] {
            assert_eq!(expand_class_ingredient(&fragment, &tags), slab.clone(), "{fragment}");
        }
        assert_eq!(
            expand_class_ingredient(&json!([["#horizon:class/slab"]]), &tags),
            None
        );
        assert!(!refers_to_class(&json!([["#horizon:class/slab"]])));
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredients": [[["#horizon:class/slab"]]]}),
                &tags
            ),
            None
        );
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredient": [[{"item": "minecraft:stone"},
                                        "#horizon:class/slab"]]}),
                &tags
            ),
            None
        );
        // Shapeless `ingredients` must be a list of slots: a
        // non-array value names no class and sweeps no exact
        // item into a sibling slot's expansion.
        for fragment in [
            json!({"ingredients": "#horizon:class/slab"}),
            json!({"ingredients": {"tag": "horizon:class/slab"}}),
            json!({"ingredients": {"item": "minecraft:stone"},
                   "base": "#horizon:class/slab"}),
        ] {
            let expected = if fragment.get("base").is_some() {
                slab.clone()
            } else {
                None
            };
            assert_eq!(expand_class_ingredient(&fragment, &tags), expected, "{fragment}");
        }
        assert!(!refers_to_class(
            &json!({"ingredients": "#horizon:class/slab"})
        ));
    }

    #[test]
    fn containers_and_wrapper_only_at_fragment_top_level() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [
                ("minecraft:oak_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:sand", vec!["SandBlock", "Block"]),
            ],
        );
        let slab = Some(vec!["minecraft:oak_slab".to_owned()]);
        // At a fragment's top level the container keys and the
        // `ingredient` wrapper still name their slots.
        assert_eq!(
            expand_class_ingredient(
                &json!({"template": {"item": "minecraft:stone"},
                        "base": "#horizon:class/slab"}),
                &tags
            ),
            slab.clone()
        );
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredient": {"tag": "horizon:class/slab"}}),
                &tags
            ),
            slab.clone()
        );
        // Nested inside a slot or an alternatives array they are
        // malformed: they name no class at all, in any wrapping
        // position.
        for fragment in [
            json!([{"base": "#horizon:class/slab"}]),
            json!([{"key": {"X": "#horizon:class/slab"}}]),
            json!({"ingredient": {"ingredients": ["#horizon:class/slab"]}}),
            json!({"ingredient": {"ingredient": "#horizon:class/slab"}}),
            json!({"ingredients": [{"base": "#horizon:class/slab"}]}),
            json!({"ingredients": [{"ingredient": "#horizon:class/slab"}]}),
            json!({"key": {"X": {"ingredients": ["#horizon:class/slab"]}}}),
        ] {
            assert_eq!(expand_class_ingredient(&fragment, &tags), None, "{fragment}");
            assert!(!refers_to_class(&fragment), "{fragment}");
        }
        // Nor do they widen a sibling class tag's slot with an
        // exact item (or another class) smuggled through a nested
        // container or wrapper.
        for fragment in [
            json!([{"base": ["minecraft:stone", "#horizon:class/sand"]},
                   "#horizon:class/slab"]),
            json!([{"ingredient": {"item": "minecraft:stone"}},
                   "#horizon:class/slab"]),
            json!({"ingredients": [[{"ingredient": {"item": "minecraft:stone"}},
                                     "#horizon:class/slab"]]}),
        ] {
            assert_eq!(expand_class_ingredient(&fragment, &tags), slab.clone(), "{fragment}");
        }
    }

    #[test]
    fn duplicate_exact_alternatives_expand_once() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [("minecraft:oak_slab", vec!["SlabBlock", "Block"])],
        );
        // A long alternatives list repeating one exact item beside
        // a class tag expands to that item once (deduplication is
        // the expansion's final sort/dedup, not a per-item scan).
        let mut alternatives = vec![json!("#horizon:class/slab")];
        alternatives.extend((0..64).map(|_| json!({"item": "minecraft:stone"})));
        alternatives.extend((0..64).map(|_| json!("minecraft:stone")));
        assert_eq!(
            expand_class_ingredient(&Value::Array(alternatives), &tags),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // Repetition does not widen a separate slot either: the
        // exact item stays scoped to its own consumed slot.
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredients": ["minecraft:stone", "minecraft:stone",
                                         "#horizon:class/slab"]}),
                &tags
            ),
            Some(vec!["minecraft:oak_slab".to_owned()])
        );
    }

    #[test]
    fn non_class_tag_alternatives_beside_a_class_expand_from_the_map() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [("minecraft:oak_slab", vec!["SlabBlock", "Block"])],
        );
        // A vanilla tag in the same map (add_memberships leaves
        // non-`horizon:` tags untouched), with one malformed
        // member that must never expand.
        tags.insert(
            "minecraft:planks".to_owned(),
            [
                "minecraft:oak_planks".to_owned(),
                "minecraft:spruce_planks".to_owned(),
                "bad member".to_owned(),
            ]
            .into_iter()
            .collect(),
        );
        let slab = Some(vec!["minecraft:oak_slab".to_owned()]);
        let slab_and_planks = Some(vec![
            "minecraft:oak_planks".to_owned(),
            "minecraft:oak_slab".to_owned(),
            "minecraft:spruce_planks".to_owned(),
        ]);
        // Every tag-reference form beside a class tag in the
        // same slot unions the vanilla tag's members in:
        // dropping the alternative would narrow the recipe,
        // exactly as dropping an exact item would.
        for fragment in [
            json!([{"tag": "minecraft:planks"}, "#horizon:class/slab"]),
            json!([{"tag": "#minecraft:planks"}, "#horizon:class/slab"]),
            json!(["#minecraft:planks", "#horizon:class/slab"]),
            json!({"items": ["#minecraft:planks", "#horizon:class/slab"]}),
            json!({"ingredient": ["#minecraft:planks",
                                  "#horizon:class/slab"]}),
            json!({"ingredients": [[{"tag": "minecraft:planks"},
                                     "#horizon:class/slab"]]}),
        ] {
            assert_eq!(
                expand_class_ingredient(&fragment, &tags),
                slab_and_planks.clone(),
                "{fragment}"
            );
        }
        // A non-class tag alone names no class: the caller
        // keeps its own ingredient, as before.
        assert_eq!(
            expand_class_ingredient(&json!("#minecraft:planks"), &tags),
            None
        );
        assert!(!refers_to_class(&json!({"tag": "minecraft:planks"})));
        // Separate slots are separate consumed items: a vanilla
        // tag in a slot naming no class tag must not widen the
        // slab slot's expansion, in any container form.
        for fragment in [
            json!({"ingredients": [{"tag": "minecraft:planks"},
                                   "#horizon:class/slab"]}),
            json!({"key": {"X": "#horizon:class/slab",
                           "Y": {"tag": "minecraft:planks"}}}),
            json!({"ingredient": {"tag": "minecraft:planks"},
                   "base": "#horizon:class/slab"}),
            json!({"template": {"tag": "minecraft:planks"},
                   "base": "#horizon:class/slab"}),
        ] {
            assert_eq!(expand_class_ingredient(&fragment, &tags), slab.clone(), "{fragment}");
        }
        // Reserved `horizon:` tag alternatives are never
        // expanded from a stale map entry, and an unknown
        // vanilla tag invents no members.
        tags.insert(
            "horizon:class/not_a_class".to_owned(),
            ["minecraft:forged".to_owned()].into_iter().collect(),
        );
        tags.insert(
            "horizon:leaves".to_owned(),
            ["minecraft:forged".to_owned()].into_iter().collect(),
        );
        for fragment in [
            json!(["#horizon:class/not_a_class", "#horizon:class/slab"]),
            json!([{"tag": "horizon:leaves"}, "#horizon:class/slab"]),
            json!(["#minecraft:not_in_the_map", "#horizon:class/slab"]),
        ] {
            assert_eq!(expand_class_ingredient(&fragment, &tags), slab.clone(), "{fragment}");
        }
        // Hybrid precedence still holds: the exact item wins
        // over a sibling vanilla tag, so no planks are swept in.
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:stone",
                         "tag": "minecraft:planks"},
                        "#horizon:class/slab"]),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
    }

    #[test]
    fn overlapping_tag_members_and_exact_duplicates_expand_once() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [
                ("minecraft:oak_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:spruce_slab", vec!["SlabBlock", "Block"]),
            ],
        );
        // A non-class tag alternative whose members overlap the
        // class tag's (oak_slab is in both) and repeat an exact
        // alternative: the borrowed-id sort/dedup must still
        // yield each surviving id exactly once, sorted, with
        // malformed members of either set dropped.
        tags.insert(
            "minecraft:wooden_slabs".to_owned(),
            [
                "minecraft:oak_slab".to_owned(),
                "minecraft:birch_slab".to_owned(),
                "bad member".to_owned(),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:oak_slab"},
                        "minecraft:birch_slab",
                        "#minecraft:wooden_slabs",
                        "#horizon:class/slab"]),
                &tags
            ),
            Some(vec![
                "minecraft:birch_slab".to_owned(),
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned()
            ])
        );
    }

    #[test]
    fn borrowed_alternatives_and_tag_references_expand_without_widening_slots() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [("minecraft:oak_slab", vec!["SlabBlock", "Block"])],
        );
        tags.insert(
            "minecraft:planks".to_owned(),
            ["minecraft:oak_planks".to_owned()].into_iter().collect(),
        );
        // Exact alternatives in every form (`item` object, bare
        // string, `items` list) and both tag kinds beside a
        // class tag in one slot still union exactly once each,
        // however often they repeat: the ids are borrowed from
        // the fragment while scanning, and only the surviving
        // expansion is owned.
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:stone"},
                        "minecraft:dirt",
                        {"items": ["minecraft:gravel", "#minecraft:planks",
                                   "minecraft:stone"]},
                        "#horizon:class/slab",
                        {"tag": "horizon:class/slab"},
                        "#minecraft:planks",
                        "minecraft:dirt"]),
                &tags
            ),
            Some(vec![
                "minecraft:dirt".to_owned(),
                "minecraft:gravel".to_owned(),
                "minecraft:oak_planks".to_owned(),
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // Borrowed alternatives from a separate slot naming no
        // class tag are still discarded whole, not widened into
        // the class slot's expansion.
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredients": [[{"item": "minecraft:stone"},
                                         "#minecraft:planks"],
                                        "#horizon:class/slab"]}),
                &tags
            ),
            Some(vec!["minecraft:oak_slab".to_owned()])
        );
        // First-seen order and deduplication of the referenced
        // class tags are preserved through the borrowed scan.
        assert_eq!(
            referenced_class_tags(
                &json!({"ingredients": ["#horizon:class/slab",
                                        {"tag": "horizon:class/sand"},
                                        "#horizon:class/slab"]})
            ),
            vec![
                "horizon:class/slab".to_owned(),
                "horizon:class/sand".to_owned()
            ]
        );
    }

    #[test]
    fn canonical_id_table_lookup_preserves_edge_cases() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [("minecraft:oak_slab", vec!["SlabBlock", "Block"])],
        );
        let slab = vec!["minecraft:oak_slab".to_owned()];
        // Syntactically canonical alternatives expand beside the
        // class tag: `/` only in the path, `.`/`-`/`_`/`0-9` in
        // either part, a `...` namespace or path segment (only
        // exactly `.` / `..` are dot segments), and a namespace
        // merely starting with the reserved name.
        for candidate in [
            "minecraft:dirt.",
            "minecraft:.../dirt",
            "minecraft:dirt/x-y.z_2",
            // Dots beside other bytes are not dot segments, in
            // either part and on either side of a `/`: the
            // single-pass segment check must reset per segment,
            // not accumulate dots across the whole path.
            "..a:dirt",
            "minecraft:..a/dirt",
            "minecraft:a../dirt",
            "minecraft:dirt/..a",
            "...:dirt",
            "a-1.b_c:dirt",
            "horizonx:dirt",
            // The `minecraft:` fast path requires the colon: a
            // namespace merely starting with that name still
            // goes through the general namespace rules.
            "minecraftx:dirt",
        ] {
            let mut expected = slab.clone();
            expected.push(candidate.to_owned());
            expected.sort();
            assert_eq!(
                expand_class_ingredient(
                    &json!([{"item": candidate}, "#horizon:class/slab"]),
                    &tags
                ),
                Some(expected),
                "{candidate}"
            );
        }
        // Malformed alternatives never expand: dot namespaces and
        // dot/empty path segments, a `/` in the namespace, a
        // second `:`, empty parts, uppercase, padding, and the
        // reserved namespace itself.
        for candidate in [
            ".:dirt",
            "..:dirt",
            "minecraft:./dirt",
            "minecraft:../dirt",
            "minecraft:dirt/.",
            "minecraft:dirt/..",
            // Dot segments in the middle of the path, not only
            // at its ends.
            "minecraft:a/./b",
            "minecraft:a/../b",
            "minecraft:dirt//x",
            "minecraft:/dirt",
            "minecraft:dirt/",
            "minecraft:",
            // The `minecraft:` fast path skips only the known
            // namespace, never the path segment rules.
            "minecraft:.",
            "minecraft:..",
            ":dirt",
            "minecraft:dirt:x",
            "mine/craft:dirt",
            "minecraft:Dirt",
            "minecraft:dirt ",
            "horizon:dirt",
        ] {
            assert_eq!(
                expand_class_ingredient(
                    &json!([{"item": candidate}, "#horizon:class/slab"]),
                    &tags
                ),
                Some(slab.clone()),
                "{candidate}"
            );
        }
        // Membership registration applies the same predicate: a
        // slash-path member registers, a dot-segment one does not.
        add_memberships(
            &mut tags,
            [
                ("minecraft:blocks/oak_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:../oak_slab", vec!["SlabBlock", "Block"]),
            ],
        );
        assert_eq!(
            expand_class_ingredient(&json!("#horizon:class/slab"), &tags),
            Some(vec!["minecraft:blocks/oak_slab".to_owned()])
        );
    }

    #[test]
    fn empty_chain_hands_back_the_visit_and_wrapper_scoping_is_unchanged() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [
                // An empty chain is malformed data: it must not
                // burn the block's one visit…
                ("minecraft:oak_slab", vec![]),
                // …so the later valid state still registers…
                ("minecraft:oak_slab", vec!["SlabBlock", "Block"]),
                // …while a further state of the now-registered
                // block is a duplicate visit and adds nothing.
                ("minecraft:oak_slab", vec!["LeavesBlock"]),
                ("minecraft:sand", vec!["SandBlock", "Block"]),
            ],
        );
        assert!(tags["horizon:class/slab"].contains("minecraft:oak_slab"));
        assert!(!tags["horizon:class/leaves"].contains("minecraft:oak_slab"));
        // A non-container sibling (`result`) does not scope the
        // `ingredient` wrapper: its alternatives still bubble
        // into this slot, and the result item is not swept in.
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredient": [{"item": "minecraft:stone"},
                                       "#horizon:class/slab"],
                        "result": {"item": "minecraft:diamond"}}),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // A container sibling (`material`) still scopes the
        // wrapper as its own consumed slot: its exact item
        // must not widen the material slot's expansion.
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredient": {"item": "minecraft:stone"},
                        "material": "#horizon:class/slab"}),
                &tags
            ),
            Some(vec!["minecraft:oak_slab".to_owned()])
        );
        // A descriptor object beside a container key is still
        // a descriptor, not a fragment: the container key
        // names no slot and sweeps no sand into the expansion.
        assert_eq!(
            expand_class_ingredient(
                &json!({"tag": "horizon:class/slab",
                        "base": "#horizon:class/sand"}),
                &tags
            ),
            Some(vec!["minecraft:oak_slab".to_owned()])
        );
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:stone",
                         "base": "#horizon:class/sand"},
                        "#horizon:class/slab"]),
                &tags
            ),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
    }

    #[test]
    fn single_key_scan_and_single_pass_expansion_keep_the_same_answers() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [
                ("minecraft:oak_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:spruce_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:sand", vec!["SandBlock", "Block"]),
            ],
        );
        tags.insert(
            "minecraft:wooden_slabs".to_owned(),
            [
                "minecraft:oak_slab".to_owned(),
                "minecraft:birch_slab".to_owned(),
            ]
            .into_iter()
            .collect(),
        );
        // Many unrelated metadata keys around the wrapper do not
        // change its scoping: without a container sibling its
        // alternatives still bubble into this slot, and the
        // result/metadata items are never swept in.
        let mut fragment = serde_json::Map::new();
        for i in 0..16 {
            fragment.insert(format!("meta_{i}"), json!({"item": "minecraft:diamond"}));
        }
        fragment.insert(
            "ingredient".to_owned(),
            json!([{"item": "minecraft:stone"}, "#horizon:class/slab"]),
        );
        fragment.insert("result".to_owned(), json!({"item": "minecraft:emerald"}));
        assert_eq!(
            expand_class_ingredient(&Value::Object(fragment.clone()), &tags),
            Some(vec![
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // One container sibling among the same metadata keys
        // still scopes the wrapper as its own consumed slot:
        // its exact item must not widen the material slot.
        fragment.insert(
            "ingredient".to_owned(),
            json!({"item": "minecraft:stone"}),
        );
        fragment.insert("material".to_owned(), json!("#horizon:class/sand"));
        assert_eq!(
            expand_class_ingredient(&Value::Object(fragment), &tags),
            Some(vec!["minecraft:sand".to_owned()])
        );
        // Two class tags, a non-class tag alternative and exact
        // alternatives in one slot union through the single
        // reserve-as-you-go pass exactly once each, sorted,
        // however the sets overlap.
        assert_eq!(
            expand_class_ingredient(
                &json!(["#horizon:class/slab",
                        "#horizon:class/sand",
                        "#minecraft:wooden_slabs",
                        {"item": "minecraft:oak_slab"},
                        "minecraft:stone",
                        "minecraft:stone"]),
                &tags
            ),
            Some(vec![
                "minecraft:birch_slab".to_owned(),
                "minecraft:oak_slab".to_owned(),
                "minecraft:sand".to_owned(),
                "minecraft:spruce_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
    }

    #[test]
    fn repeated_class_in_a_later_slot_keeps_that_slots_alternatives() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [("minecraft:oak_slab", vec!["SlabBlock", "Block"])],
        );
        tags.insert(
            "minecraft:planks".to_owned(),
            ["minecraft:oak_planks".to_owned()].into_iter().collect(),
        );
        tags.insert(
            "minecraft:logs".to_owned(),
            ["minecraft:oak_log".to_owned()].into_iter().collect(),
        );
        // Slots are scanned into the caller's vectors and a
        // no-class slot's alternatives are truncated back, so:
        // the first slot's gravel/logs are dropped whole; the
        // second slot keeps stone/planks; the third slot names
        // the same class again (the collected class list does
        // not grow) yet still keeps its dirt; the fourth slot
        // drops bedrock without dropping the planks an earlier
        // slot already collected; and the fifth slot's repeated
        // class, in object form, now keeps the logs alternative.
        assert_eq!(
            expand_class_ingredient(
                &json!({"ingredients": [
                    ["#minecraft:logs", "minecraft:gravel"],
                    ["#horizon:class/slab", "minecraft:stone",
                     "#minecraft:planks"],
                    ["#horizon:class/slab", "minecraft:dirt"],
                    ["minecraft:bedrock", "#minecraft:planks"],
                    [{"tag": "horizon:class/slab"}, "#minecraft:logs"],
                ]}),
                &tags
            ),
            Some(vec![
                "minecraft:dirt".to_owned(),
                "minecraft:oak_log".to_owned(),
                "minecraft:oak_planks".to_owned(),
                "minecraft:oak_slab".to_owned(),
                "minecraft:stone".to_owned()
            ])
        );
        // The same repeated-class scoping in the other
        // separate-slot container forms: shaped `key` symbols
        // and smithing slots each keep their own alternative
        // beside the repeated class, and a no-class slot's
        // exact item is still dropped.
        let expected = Some(vec![
            "minecraft:dirt".to_owned(),
            "minecraft:oak_slab".to_owned(),
            "minecraft:stone".to_owned(),
        ]);
        for fragment in [
            json!({"key": {"X": ["#horizon:class/slab", "minecraft:stone"],
                           "Y": ["#horizon:class/slab", "minecraft:dirt"],
                           "Z": "minecraft:gravel"}}),
            json!({"template": ["#horizon:class/slab", "minecraft:stone"],
                   "base": ["#horizon:class/slab", "minecraft:dirt"],
                   "addition": "minecraft:gravel"}),
        ] {
            assert_eq!(expand_class_ingredient(&fragment, &tags), expected, "{fragment}");
        }
    }

    #[test]
    fn presized_membership_rebuild_registers_every_block() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        tags.insert(
            "minecraft:planks".to_owned(),
            ["minecraft:oak_planks".to_owned()].into_iter().collect(),
        );
        // Bulk registration through an iterator whose size hint
        // is exact (the presized visited set) registers every
        // block in every class of its chain, creates every
        // class tag, and leaves the non-`horizon:` tag alone.
        let blocks: Vec<String> = (0..256).map(|i| format!("minecraft:block_{i}")).collect();
        add_memberships(
            &mut tags,
            blocks
                .iter()
                .map(|block| (block.as_str(), ["SlabBlock", "Block"])),
        );
        for class in Class::ALL {
            assert!(tags.contains_key(class.tag()), "missing {}", class.tag());
        }
        assert_eq!(tags["horizon:class/slab"].len(), 256);
        assert_eq!(tags["horizon:class/block"].len(), 256);
        assert!(tags["minecraft:planks"].contains("minecraft:oak_planks"));
        // An iterator reporting no lower bound (a filter, so
        // the visited set starts unpresized) rebuilds the same
        // memberships and clears the previous call's classes.
        add_memberships(
            &mut tags,
            blocks
                .iter()
                .filter(|_| true)
                .map(|block| (block.as_str(), ["LeavesBlock"])),
        );
        assert_eq!(tags["horizon:class/leaves"].len(), 256);
        assert!(tags["horizon:class/slab"].is_empty());
        assert!(tags["minecraft:planks"].contains("minecraft:oak_planks"));
    }

    #[test]
    fn single_nonempty_set_expands_sorted_unique_and_overlaps_still_dedup() {
        // One non-empty contributing set (the other referenced
        // class is missing from the map, or present but empty)
        // and no exact alternatives: the expansion is that set's
        // canonical members, sorted, each once -- the case that
        // no longer pays the dedup scan.
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        tags.insert(
            "horizon:class/slab".to_owned(),
            [
                "minecraft:spruce_slab".to_owned(),
                "minecraft:oak_slab".to_owned(),
                "bad member".to_owned(),
            ]
            .into_iter()
            .collect(),
        );
        let slab = Some(vec![
            "minecraft:oak_slab".to_owned(),
            "minecraft:spruce_slab".to_owned(),
        ]);
        assert_eq!(
            expand_class_ingredient(
                &json!(["#horizon:class/slab", "#horizon:class/leaves"]),
                &tags
            ),
            slab.clone()
        );
        tags.insert("horizon:class/leaves".to_owned(), HashSet::new());
        assert_eq!(
            expand_class_ingredient(
                &json!(["#horizon:class/leaves", "#horizon:class/slab"]),
                &tags
            ),
            slab.clone()
        );
        // The single contributing set may be the non-class tag
        // alternative while the referenced class has no set.
        tags.insert(
            "minecraft:planks".to_owned(),
            [
                "minecraft:spruce_planks".to_owned(),
                "minecraft:oak_planks".to_owned(),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(
            expand_class_ingredient(
                &json!(["#minecraft:planks", "#horizon:class/leaves"]),
                &tags
            ),
            Some(vec![
                "minecraft:oak_planks".to_owned(),
                "minecraft:spruce_planks".to_owned()
            ])
        );
        // Two non-empty sets overlapping on a member still
        // deduplicate, as does an exact alternative repeating
        // a member of the single set.
        tags.insert(
            "minecraft:wooden_slabs".to_owned(),
            [
                "minecraft:oak_slab".to_owned(),
                "minecraft:birch_slab".to_owned(),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(
            expand_class_ingredient(
                &json!(["#minecraft:wooden_slabs", "#horizon:class/slab"]),
                &tags
            ),
            Some(vec![
                "minecraft:birch_slab".to_owned(),
                "minecraft:oak_slab".to_owned(),
                "minecraft:spruce_slab".to_owned()
            ])
        );
        assert_eq!(
            expand_class_ingredient(
                &json!([{"item": "minecraft:oak_slab"},
                        "minecraft:oak_slab",
                        "#horizon:class/slab"]),
                &tags
            ),
            slab
        );
    }

    #[test]
    fn container_key_arms_expand_each_slot_and_scope_the_wrapper() {
        let mut tags: HashMap<String, HashSet<String>> = HashMap::new();
        add_memberships(
            &mut tags,
            [
                ("minecraft:oak_slab", vec!["SlabBlock", "Block"]),
                ("minecraft:sand", vec!["SandBlock", "Block"]),
            ],
        );
        let slab = Some(vec!["minecraft:oak_slab".to_owned()]);
        // Every separate-slot container key named by the match
        // arms behaves alike: alone at fragment level it is a
        // slot whose class expands; beside an `ingredient`
        // wrapper it scopes that wrapper as its own consumed
        // slot (the wrapper's exact item must not widen this
        // expansion); beside a descriptor key it is ignored,
        // not read as a further slot (no sand swept in); and
        // nested inside an alternatives array it is malformed
        // and names no class.
        for container in ["template", "base", "addition", "input", "material", "reagent"] {
            let mut fragment = serde_json::Map::new();
            fragment.insert(container.to_owned(), json!("#horizon:class/slab"));
            fragment.insert("result".to_owned(), json!({"item": "minecraft:diamond"}));
            assert_eq!(
                expand_class_ingredient(&Value::Object(fragment), &tags),
                slab,
                "{container} alone"
            );
            let mut fragment = serde_json::Map::new();
            fragment.insert(
                "ingredient".to_owned(),
                json!({"item": "minecraft:stone"}),
            );
            fragment.insert(container.to_owned(), json!("#horizon:class/slab"));
            assert_eq!(
                expand_class_ingredient(&Value::Object(fragment), &tags),
                slab,
                "{container} scopes the wrapper"
            );
            let mut fragment = serde_json::Map::new();
            fragment.insert("tag".to_owned(), json!("horizon:class/slab"));
            fragment.insert(container.to_owned(), json!("#horizon:class/sand"));
            assert_eq!(
                expand_class_ingredient(&Value::Object(fragment), &tags),
                slab,
                "{container} beside a descriptor"
            );
            let mut nested = serde_json::Map::new();
            nested.insert(container.to_owned(), json!("#horizon:class/sand"));
            assert_eq!(
                expand_class_ingredient(
                    &json!([Value::Object(nested), "#horizon:class/slab"]),
                    &tags
                ),
                slab,
                "{container} nested in alternatives"
            );
        }
    }
}

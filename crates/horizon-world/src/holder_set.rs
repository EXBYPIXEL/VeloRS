//! Holder sets as data files write them, read by one decoder for every field
//! vanilla types as a `HolderSet`: an id, a `#tag`, a list of ids and
//! `#tag`s expanded in place (Bedrock-authored lists mix both, as the
//! enchantment/location readers already harmonized), and NeoForge's
//! `neoforge:any`, `neoforge:and` /
//! `neoforge:or` (`values`) and `neoforge:not` (`value`) objects, nested freely
//! (`AnyHolderSet`, `AndHolderSet`, `OrHolderSet`, `NotHolderSet`).
//! Mod-defined holder-set types wait on the typed codec foundation (arismoko/horizon#811).
use serde_json::Value;
use std::collections::BTreeSet;

/// One registry, as a reader binds it: what an id and a tag resolve to.
pub trait HolderLookup {
    type Id: Ord + Clone;
    /// The registry's entry noun in errors (`biome`, `block`, `item`...).
    fn what(&self) -> &str;
    /// The members one entry id stands for (a block stands for all its states).
    fn entry(&self, id: &str) -> Result<Vec<Self::Id>, String>;
    /// A tag's members; `tag` has no `#`.
    fn tag(&self, tag: &str) -> Result<Vec<Self::Id>, String>;
    /// Every entry: what `any` holds and what `not` takes its value from.
    fn all(&self) -> Result<Vec<Self::Id>, String>;
}

/// Deepest combinator nesting `resolve` follows. `serde_json` already
/// refuses to parse past 128 levels, so no data file it read can hit this;
/// the cap only stops a programmatically built value from recursing until
/// the stack overflows instead of returning an error.
const MAX_DEPTH: usize = 128;

/// The members `value` names in `lookup`'s registry, in holder-set order
/// without repeats: `or` concatenates its values, `and` keeps its first
/// value's order, `any` and `not` follow `all`.
pub fn resolve<L: HolderLookup + ?Sized>(value: &Value, lookup: &L) -> Result<Vec<L::Id>, String> {
    resolve_at(value, lookup, 0)
}

fn resolve_at<L: HolderLookup + ?Sized>(
    value: &Value,
    lookup: &L,
    depth: usize,
) -> Result<Vec<L::Id>, String> {
    if depth > MAX_DEPTH {
        return Err(format!(
            "{} holder set nested past {MAX_DEPTH} combinators",
            lookup.what()
        ));
    }
    Ok(match value {
        Value::String(name) => unique(named(name, lookup)?),
        Value::Array(list) => {
            let mut out = Vec::new();
            for element in list {
                let id = element.as_str().ok_or_else(|| {
                    format!("a {} list holds ids and #tags only", lookup.what())
                })?;
                // A `#tag` in a list expands in place, in holder-set
                // order: rejecting it failed the whole set (and every
                // combinator nesting the list) for a form the other
                // readers of this engine already resolve, so a mixed
                // list silently matched nothing or refused to load.
                out.extend(named(id, lookup)?);
            }
            unique(out)
        }
        Value::Object(object) => {
            // Dispatch is by full id: a bare `any` is `minecraft:any`,
            // not NeoForge's, so only the `neoforge:` spellings read.
            let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
            // A field belonging to another combinator is never read, so
            // honouring the object anyway silently changes its meaning:
            // `neoforge:any` carrying `values` widened to the whole
            // universe, and `neoforge:or` carrying `value` dropped that
            // member. Refuse instead of publishing a set the file did
            // not write. (Unrelated extra fields stay ignored, as the
            // vanilla codec ignores them.)
            let stray = match kind {
                "neoforge:any" => ["values", "value"]
                    .into_iter()
                    .find(|field| object.contains_key(*field)),
                "neoforge:and" | "neoforge:or" => {
                    object.contains_key("value").then_some("value")
                }
                "neoforge:not" => object.contains_key("values").then_some("values"),
                _ => None,
            };
            if let Some(field) = stray {
                return Err(format!(
                    "{} holder set {kind}: stray {field} field",
                    lookup.what()
                ));
            }
            match kind {
                "neoforge:any" => unique(lookup.all()?),
                "neoforge:or" | "neoforge:and" => {
                    let values =
                        object.get("values").and_then(Value::as_array).ok_or_else(|| {
                            format!("{} holder set {kind}: values is not a list", lookup.what())
                        })?;
                    let mut sets = values.iter().map(|v| resolve_at(v, lookup, depth + 1));
                    let first = match sets.next() {
                        Some(first) => first?,
                        None => Vec::new(),
                    };
                    if kind == "neoforge:or" {
                        let mut out = first;
                        for set in sets {
                            out.extend(set?);
                        }
                        unique(out)
                    } else {
                        let mut out = first;
                        for set in sets {
                            // Sort the membership side in place and binary
                            // search it: collecting it into a `BTreeSet`
                            // allocated a tree node per member on every
                            // `and`, for the same comparisons. Only the
                            // membership copy is reordered, so `out` keeps
                            // the first value's order.
                            let mut set = set?;
                            set.sort_unstable();
                            out.retain(|id| set.binary_search(id).is_ok());
                        }
                        out
                    }
                }
                "neoforge:not" => {
                    let value = object
                        .get("value")
                        .ok_or_else(|| format!("{} holder set {kind}: no value", lookup.what()))?;
                    // As in `and` above: sort the excluded set in place
                    // instead of allocating a `BTreeSet` node per member;
                    // the universe side keeps `all`'s order.
                    let mut inner = resolve_at(value, lookup, depth + 1)?;
                    inner.sort_unstable();
                    unique(lookup.all()?)
                        .into_iter()
                        .filter(|id| inner.binary_search(id).is_err())
                        .collect()
                }
                _ => return Err(format!("{} set type {kind:?} is not read", lookup.what())),
            }
        }
        _ => return Err(format!("not a {} id, tag or list", lookup.what())),
    })
}

/// The members one written name stands for: an id, or a `#tag` expanded
/// in place. A name that names nothing is refused here rather than left
/// to the lookup: a passthrough lookup (loot's, which keeps ids it
/// cannot canonicalize) turned `""` into a phantom member and `"#"`
/// into a silently empty set, publishing a set the file did not write.
/// The same held for its near spellings — whitespace alone, an empty
/// path (`"minecraft:"`, `"#:"`, which vanilla's identifier parse
/// accepts but no registry entry or tag answers to), its mirror an
/// empty namespace (`":plains"`, `"#:logs"` — likewise answered by no
/// entry or tag, yet the passthrough lookup kept both as phantoms),
/// and a second `#`
/// (`"##minecraft:logs"`: the tag-key codec strips one `#` and the
/// identifier after it cannot start with another, yet the fluid
/// lookup stripped that one too and resolved the set). A `#` or a
/// second `:` anywhere else in the name (`"minecraft:stick#x"`,
/// `"minecraft:stick:extra"`, `"#minecraft:logs:extra"`) is the same
/// phantom: no identifier charset admits either past the one leading
/// `#` / namespace colon, canonicalization fails, and the passthrough
/// lookup kept the whole spelling as a member no entry answers to.
/// Whitespace inside the trimmed name (`"minecraft:sti ck"`,
/// `"#minecraft:lo gs"`, `"minecraft :stick"`) is the same phantom:
/// trimming harmonizes only the ends, and no identifier charset
/// admits a space or tab between them. Only shapes no
/// lookup can resolve are refused, so a lookup's own harmonized
/// spellings (trimmed, case-folded) still reach it untouched.
fn named<L: HolderLookup + ?Sized>(name: &str, lookup: &L) -> Result<Vec<L::Id>, String> {
    let (kind, body) = match name.strip_prefix('#') {
        Some(tag) => ("#tag", tag),
        None => ("id", name),
    };
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(format!(
            "a {} holder set names an empty {kind}",
            lookup.what()
        ));
    }
    if trimmed.contains('#') {
        return Err(if kind == "#tag" && trimmed.starts_with('#') {
            format!("a {} holder set names a #tag with a second #", lookup.what())
        } else {
            format!(
                "a {} holder set names a {kind} with a # in it",
                lookup.what()
            )
        });
    }
    if let Some((namespace, path)) = trimmed.split_once(':') {
        let part = if namespace.trim().is_empty() {
            Some("namespace")
        } else if path.trim().is_empty() {
            Some("path")
        } else {
            None
        };
        if let Some(part) = part {
            return Err(format!(
                "a {} holder set names a {kind} with an empty {part}",
                lookup.what()
            ));
        }
        if path.contains(':') {
            return Err(format!(
                "a {} holder set names a {kind} with a second :",
                lookup.what()
            ));
        }
    }
    // `trimmed` has no whitespace at its ends, so any left is inside
    // the name, where no identifier charset admits it; outer
    // whitespace stays the lookup's trimmed spelling, untouched.
    if trimmed.chars().any(char::is_whitespace) {
        return Err(format!(
            "a {} holder set names a {kind} with whitespace in it",
            lookup.what()
        ));
    }
    if kind == "#tag" {
        lookup.tag(body)
    } else {
        lookup.entry(body)
    }
}

/// `ids` in order, each first occurrence kept. The seen set borrows the
/// ids instead of cloning each one into it: for the string-id registries
/// (loot, enchantment) every `any`/`not`/`or`/list resolution cloned —
/// and allocated — every member string just to dedupe it. First
/// occurrences are marked in a bitset (one bit per id), then the vector
/// compacts in place, so deduping allocates no id and no second vector.
fn unique<T: Ord>(mut ids: Vec<T>) -> Vec<T> {
    if ids.len() < 2 {
        return ids;
    }
    // Most holder sets are a handful of members: dedupe those by scanning
    // the kept prefix in place, instead of allocating a `BTreeSet` and a
    // keep-bitset for a set that fits in a few comparisons. The scan is
    // bounded by the threshold, so its quadratic term stays tiny; larger
    // sets keep the tree path below. Swapping each first occurrence into
    // the kept prefix preserves first-occurrence order exactly, and the
    // elements swapped back are repeats already passed over.
    const SMALL: usize = 32;
    if ids.len() <= SMALL {
        let mut write = 0;
        for read in 0..ids.len() {
            if !ids[..write].contains(&ids[read]) {
                ids.swap(write, read);
                write += 1;
            }
        }
        ids.truncate(write);
        return ids;
    }
    let mut keep = vec![0u64; ids.len().div_ceil(64)];
    {
        let mut seen = BTreeSet::new();
        for (index, id) in ids.iter().enumerate() {
            if seen.insert(id) {
                keep[index / 64] |= 1 << (index % 64);
            }
        }
    }
    let mut index = 0;
    ids.retain(|_| {
        let kept = keep[index / 64] >> (index % 64) & 1 == 1;
        index += 1;
        kept
    });
    ids
}

/// The ids a holder set names in a registry of string ids: the shape loot,
/// enchantment and biome-modifier readers keep.
pub struct StringLookup<'a> {
    pub what: &'a str,
    /// The registry's ids; `None` when the reader can't list them, so `any`
    /// and `not` fail with an error naming the registry.
    pub ids: Option<&'a dyn Fn() -> Vec<String>>,
    pub tag: &'a dyn Fn(&str) -> Result<Vec<String>, String>,
    /// What one id stands for: itself, or an error for an id the reader refuses.
    pub entry: &'a dyn Fn(&str) -> Result<Vec<String>, String>,
}
impl HolderLookup for StringLookup<'_> {
    type Id = String;
    fn what(&self) -> &str {
        self.what
    }
    fn entry(&self, id: &str) -> Result<Vec<String>, String> {
        (self.entry)(id)
    }
    fn tag(&self, tag: &str) -> Result<Vec<String>, String> {
        (self.tag)(tag)
    }
    fn all(&self) -> Result<Vec<String>, String> {
        self.ids
            .map(|ids| ids())
            .ok_or_else(|| format!("{} universe is unavailable", self.what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Biomes;
    impl HolderLookup for Biomes {
        type Id = &'static str;
        fn what(&self) -> &str {
            "biome"
        }
        fn entry(&self, id: &str) -> Result<Vec<&'static str>, String> {
            ["minecraft:plains", "minecraft:ocean", "minecraft:desert"]
                .into_iter()
                .find(|b| *b == id)
                .map(|b| vec![b])
                .ok_or_else(|| format!("unknown biome {id}"))
        }
        fn tag(&self, tag: &str) -> Result<Vec<&'static str>, String> {
            match tag {
                "minecraft:is_ocean" => Ok(vec!["minecraft:ocean"]),
                "minecraft:is_dry" => Ok(vec!["minecraft:desert"]),
                _ => Err(format!("unknown biome tag {tag}")),
            }
        }
        fn all(&self) -> Result<Vec<&'static str>, String> {
            Ok(vec![
                "minecraft:plains",
                "minecraft:ocean",
                "minecraft:desert",
            ])
        }
    }

    fn set(value: Value) -> Result<Vec<&'static str>, String> {
        resolve(&value, &Biomes)
    }

    #[test]
    fn unavailable_universes_and_missing_object_fields_name_the_registry() {
        let lookup = StringLookup {
            what: "instrument",
            ids: None,
            tag: &|_| Ok(Vec::new()),
            entry: &|id| Ok(vec![id.to_owned()]),
        };
        for value in [
            json!({"type":"neoforge:any"}),
            json!({"type":"neoforge:not", "value":[]}),
        ] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("instrument") && error.contains("unavailable"),
                "{error}"
            );
        }
        for kind in ["neoforge:and", "neoforge:or", "neoforge:not"] {
            let error = resolve(&json!({"type":kind}), &lookup).unwrap_err();
            assert!(
                error.contains("instrument") && error.contains(kind),
                "{error}"
            );
        }
    }

    #[test]
    fn plain_forms_resolve_as_vanilla_reads_them() {
        assert_eq!(set(json!("minecraft:plains")), Ok(vec!["minecraft:plains"]));
        assert_eq!(
            set(json!("#minecraft:is_ocean")),
            Ok(vec!["minecraft:ocean"])
        );
        assert_eq!(
            set(json!([
                "minecraft:plains",
                "minecraft:desert",
                "minecraft:plains"
            ])),
            Ok(vec!["minecraft:plains", "minecraft:desert"])
        );
        // A `#tag` inside a list expands in place (deduped against the
        // ids around it), including nested inside a combinator.
        assert_eq!(
            set(json!([
                "minecraft:plains",
                "#minecraft:is_ocean",
                "minecraft:ocean",
                "#minecraft:is_dry"
            ])),
            Ok(vec![
                "minecraft:plains",
                "minecraft:ocean",
                "minecraft:desert"
            ])
        );
        assert_eq!(
            set(json!({"type": "neoforge:or", "values": [
                ["#minecraft:is_ocean"], "minecraft:plains"
            ]})),
            Ok(vec!["minecraft:ocean", "minecraft:plains"])
        );
        assert!(set(json!(["#minecraft:missing"])).is_err());
        assert!(set(json!([3])).is_err());
        assert!(set(json!(3)).is_err());
    }

    #[test]
    fn neoforge_objects_nest() {
        assert_eq!(
            set(json!({"type": "neoforge:not", "value": "#minecraft:is_ocean"})),
            Ok(vec!["minecraft:plains", "minecraft:desert"])
        );
        assert_eq!(
            set(json!({"type": "neoforge:and", "values": [
                {"type": "neoforge:any"},
                {"type": "neoforge:not", "value": {"type": "neoforge:or", "values": [
                    "#minecraft:is_ocean", "minecraft:plains"]}}
            ]})),
            Ok(vec!["minecraft:desert"])
        );
        assert_eq!(set(json!({"type": "neoforge:any"})).unwrap().len(), 3);
        assert!(set(json!({"type": "neoforge:or"})).is_err());
        assert!(set(json!({"type": "example:custom"})).is_err());
    }

    #[test]
    fn empty_and_or_hold_nothing_and_and_keeps_first_order() {
        // NeoForge `AndHolderSet.createSet`/`OrHolderSet` on no components
        // materialise the empty set (not a vacuous universe).
        for kind in ["neoforge:and", "neoforge:or"] {
            assert_eq!(
                set(json!({"type": kind, "values": []})),
                Ok(Vec::new()),
                "{kind}"
            );
        }
        // `and` intersects in its first value's order, without repeats,
        // even when later values list members in another order.
        assert_eq!(
            set(json!({"type": "neoforge:and", "values": [
                ["minecraft:desert", "minecraft:plains", "minecraft:desert"],
                {"type": "neoforge:or", "values": [
                    "minecraft:plains", "minecraft:desert", "minecraft:ocean"]}
            ]})),
            Ok(vec!["minecraft:desert", "minecraft:plains"])
        );
        // A bad member anywhere in the nest fails the whole set: no
        // partial holder set is ever published to a caller.
        assert!(set(json!({"type": "neoforge:or", "values": [
            "minecraft:plains", {"type": "neoforge:not", "value": "minecraft:missing"}
        ]}))
        .is_err());
        assert!(set(json!({"type": "example:any"})).is_err());
        assert!(set(json!({"values": []})).is_err());
    }

    #[test]
    fn stray_combinator_fields_error_instead_of_changing_meaning() {
        // `any` with `values` must not silently widen to the universe,
        // `or`/`and` with `value` must not drop that member, and `not`
        // with `values` must not ignore it; each error names the
        // registry, the kind and the stray field, also nested.
        for (value, kind, field) in [
            (
                json!({"type": "neoforge:any", "values": ["minecraft:plains"]}),
                "neoforge:any",
                "values",
            ),
            (
                json!({"type": "neoforge:any", "value": "minecraft:plains"}),
                "neoforge:any",
                "value",
            ),
            (
                json!({"type": "neoforge:or", "values": ["minecraft:plains"],
                       "value": "minecraft:ocean"}),
                "neoforge:or",
                "value",
            ),
            (
                json!({"type": "neoforge:and", "values": [{"type": "neoforge:any"}],
                       "value": "minecraft:ocean"}),
                "neoforge:and",
                "value",
            ),
            (
                json!({"type": "neoforge:not", "value": "minecraft:plains",
                       "values": ["minecraft:ocean"]}),
                "neoforge:not",
                "values",
            ),
            (
                json!({"type": "neoforge:or", "values": [
                    {"type": "neoforge:any", "values": []}]}),
                "neoforge:any",
                "values",
            ),
        ] {
            let error = set(value).unwrap_err();
            assert!(
                error.contains("biome") && error.contains(kind) && error.contains(field),
                "{error}"
            );
        }
        // Unrelated extra fields stay ignored, as vanilla ignores them.
        assert_eq!(
            set(json!({"type": "neoforge:not", "value": "#minecraft:is_ocean",
                       "comment": "dry land"})),
            Ok(vec!["minecraft:plains", "minecraft:desert"])
        );
    }

    #[test]
    fn bare_type_names_are_not_neoforges_and_deep_nests_error() {
        // Dispatch is by full id: `any` alone names `minecraft:any`, a
        // type no reader here owns, exactly like `example:any` above.
        for kind in ["any", "and", "or", "not"] {
            assert!(
                set(json!({"type": kind, "values": [], "value": []})).is_err(),
                "{kind}"
            );
        }
        // A wrong-typed `values`/`type` errors naming the registry
        // instead of reading as an empty or unknown set.
        let error =
            set(json!({"type": "neoforge:or", "values": "minecraft:plains"})).unwrap_err();
        assert!(error.contains("biome") && error.contains("neoforge:or"), "{error}");
        assert!(set(json!({"type": 3, "values": []})).is_err());
        // Nesting past the cap is an error, not a stack overflow; a nest
        // inside it still resolves (double negation is the identity).
        let mut deep = json!("minecraft:plains");
        for _ in 0..(MAX_DEPTH + 2) {
            deep = json!({"type": "neoforge:not", "value": deep});
        }
        let error = set(deep).unwrap_err();
        assert!(error.contains("biome") && error.contains("nested"), "{error}");
        let mut shallow = json!("#minecraft:is_ocean");
        for _ in 0..4 {
            shallow = json!({"type": "neoforge:not", "value": shallow});
        }
        assert_eq!(set(shallow), Ok(vec!["minecraft:ocean"]));
    }

    #[test]
    fn empty_ids_and_bare_hashes_error_even_under_a_passthrough_lookup() {
        // Loot's lookup keeps an id it cannot canonicalize and reads an
        // unknown tag as empty, so only the decoder can refuse `""`
        // (a phantom member) and `"#"` (a silently empty set) — bare,
        // in a list, and nested in a combinator.
        let lookup = StringLookup {
            what: "item",
            ids: None,
            tag: &|_| Ok(Vec::new()),
            entry: &|id| Ok(vec![id.to_owned()]),
        };
        for value in [
            json!(""),
            json!("#"),
            json!(["minecraft:stick", ""]),
            json!(["#"]),
            json!({"type": "neoforge:or", "values": ["minecraft:stick", "#"]}),
        ] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("item") && error.contains("empty"),
                "{value}: {error}"
            );
        }
        assert_eq!(
            resolve(&json!("minecraft:stick"), &lookup),
            Ok(vec!["minecraft:stick".to_owned()])
        );
        // The near spellings of naming nothing refuse too: whitespace
        // alone, an empty path after the namespace colon, and a second
        // `#` (which a lookup stripping one more `#` would resolve).
        for value in [
            json!(" "),
            json!("# "),
            json!("minecraft:"),
            json!(":"),
            json!("#minecraft:"),
            json!(["minecraft:stick", "#:"]),
            json!({"type": "neoforge:or", "values": ["minecraft:"]}),
        ] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("item") && error.contains("empty"),
                "{value}: {error}"
            );
        }
        // An empty namespace is the mirror of the empty path above:
        // no entry or tag answers to `:plains`/`#:logs`, so the
        // passthrough lookup must not keep them as phantom members —
        // bare, in a list, and nested in a combinator.
        for value in [
            json!(":plains"),
            json!("#:logs"),
            json!(" :plains"),
            json!(["minecraft:stick", "#:logs"]),
            json!({"type": "neoforge:or", "values": [":plains"]}),
        ] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("item")
                    && error.contains("empty")
                    && error.contains("namespace"),
                "{value}: {error}"
            );
        }
        for value in [json!("##minecraft:logs"), json!(["##logs"])] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("item") && error.contains("second #"),
                "{value}: {error}"
            );
        }
        // A `#` or second `:` past the leading `#` / namespace colon
        // names no identifier either: canonicalization fails and the
        // passthrough lookup kept the spelling as a phantom member —
        // bare, in a list, and nested in a combinator, for ids and
        // #tags alike. The one-colon spellings still resolve.
        for value in [
            json!("minecraft:stick:extra"),
            json!("#minecraft:logs:extra"),
            json!("minecraft::stick"),
            json!(["minecraft:stick", "minecraft:stick:extra"]),
            json!({"type": "neoforge:or", "values": ["#minecraft:logs:extra"]}),
        ] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("item") && error.contains("second :"),
                "{value}: {error}"
            );
        }
        for value in [
            json!("minecraft:st#ick"),
            json!("#minecraft:lo#gs"),
            json!(["#minecraft:logs#"]),
        ] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("item") && error.contains("with a # in it"),
                "{value}: {error}"
            );
        }
        // Whitespace inside the trimmed name names no identifier
        // either: trimming harmonizes only the ends, so a space or
        // tab between them (including beside the colon) was kept as
        // a phantom id or read as a silently empty tag — bare, in a
        // list, and nested in a combinator, for ids and #tags alike.
        for value in [
            json!("minecraft:sti ck"),
            json!("#minecraft:lo gs"),
            json!("minecraft :stick"),
            json!("minecraft: stick"),
            json!(["minecraft:stick", "mine\tcraft:stick"]),
            json!({"type": "neoforge:or", "values": ["#minecraft:lo\ngs"]}),
        ] {
            let error = resolve(&value, &lookup).unwrap_err();
            assert!(
                error.contains("item") && error.contains("whitespace"),
                "{value}: {error}"
            );
        }
        // Outer whitespace is the lookup's trimmed spelling and still
        // reaches it untouched, as the one-colon spellings above do.
        assert_eq!(
            resolve(&json!(" minecraft:stick "), &lookup),
            Ok(vec![" minecraft:stick ".to_owned()])
        );
        assert_eq!(
            resolve(&json!("#minecraft:logs"), &lookup),
            Ok(Vec::<String>::new())
        );
    }

    #[test]
    fn and_and_not_membership_holds_across_a_large_universe() {
        // `and`/`not` test membership against a sorted copy of one side:
        // members at both sorted ends and the middle must be found, the
        // kept side must keep its own order, and excluded members must
        // not leak back in.
        let lookup = StringLookup {
            what: "item",
            ids: Some(&|| (0..130).map(|i| format!("minecraft:id{i:03}")).collect()),
            tag: &|_| Ok(Vec::new()),
            entry: &|id| Ok(vec![id.to_owned()]),
        };
        assert_eq!(
            resolve(
                &json!({"type": "neoforge:and", "values": [
                    ["minecraft:id129", "minecraft:id000", "minecraft:id064",
                     "minecraft:id001", "minecraft:id128"],
                    ["minecraft:id128", "minecraft:id000", "minecraft:id129"]
                ]}),
                &lookup
            ),
            Ok(vec![
                "minecraft:id129".to_owned(),
                "minecraft:id000".to_owned(),
                "minecraft:id128".to_owned()
            ])
        );
        let expected: Vec<String> = (0..130)
            .filter(|i| ![0, 64, 129].contains(i))
            .map(|i| format!("minecraft:id{i:03}"))
            .collect();
        assert_eq!(
            resolve(
                &json!({"type": "neoforge:not", "value":
                    ["minecraft:id129", "minecraft:id000", "minecraft:id064"]}),
                &lookup
            ),
            Ok(expected)
        );
    }

    #[test]
    fn unique_keeps_first_occurrences_without_cloning_ids() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CLONES: AtomicUsize = AtomicUsize::new(0);
        #[derive(Debug, Eq, PartialEq, Ord, PartialOrd)]
        struct Counted(i32);
        impl Clone for Counted {
            fn clone(&self) -> Self {
                CLONES.fetch_add(1, Ordering::Relaxed);
                Counted(self.0)
            }
        }
        // Past two 64-bit keep-words, with repeats landing in later
        // words than their first occurrence: first-occurrence order
        // holds across the word boundaries and no id is cloned (for
        // string ids that clone was an allocation per member).
        let mut ids: Vec<Counted> = (0..130).map(Counted).collect();
        ids.extend([0, 64, 129, 65, 0].map(Counted));
        CLONES.store(0, Ordering::Relaxed);
        assert_eq!(unique(ids), (0..130).map(Counted).collect::<Vec<_>>());
        assert_eq!(CLONES.load(Ordering::Relaxed), 0);
        // Small sets take the in-place prefix scan: repeats of the first
        // and last kept members and an all-same set keep first-occurrence
        // order, still without cloning, both at the scan threshold and
        // just past it (where the tree path takes over).
        CLONES.store(0, Ordering::Relaxed);
        assert_eq!(
            unique(vec![Counted(3), Counted(1), Counted(3), Counted(2), Counted(1)]),
            vec![Counted(3), Counted(1), Counted(2)]
        );
        assert_eq!(
            unique(vec![Counted(9), Counted(9), Counted(9)]),
            vec![Counted(9)]
        );
        let mut at_threshold: Vec<Counted> = (0..29).map(Counted).collect();
        at_threshold.extend([28, 0, 28].map(Counted));
        assert_eq!(at_threshold.len(), 32);
        assert_eq!(
            unique(at_threshold),
            (0..29).map(Counted).collect::<Vec<_>>()
        );
        let mut past_threshold: Vec<Counted> = (0..31).map(Counted).collect();
        past_threshold.extend([30, 0].map(Counted));
        assert_eq!(past_threshold.len(), 33);
        assert_eq!(
            unique(past_threshold),
            (0..31).map(Counted).collect::<Vec<_>>()
        );
        assert_eq!(CLONES.load(Ordering::Relaxed), 0);
        assert_eq!(unique(Vec::<Counted>::new()), Vec::new());
        assert_eq!(unique(vec![Counted(7)]), vec![Counted(7)]);
    }
}

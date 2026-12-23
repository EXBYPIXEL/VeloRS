//! Resolved fluid holder sets bound to immutable vanilla block-state identities.
//!
//! Horizon copy, harmonized to Bedrock at the tag boundary only: stored
//! tag keys are canonical (`minecraft:water`), but Bedrock-side callers
//! spell tags bare (`water`), empty-namespace (`:water`) or holder-set
//! style (`#water`). Binding and holder-set decoding funnel through
//! the one `canonical_tag` owner, and the per-position lookup
//! dispatches on the same spelling rules, so those spellings resolve
//! to the stored key while a foreign namespace (`custom:water`) is
//! never guessed vanilla. Live callers: `feature_region::water_at` via
//! `state_matches_tag`, and the `block_feature` / `state_provider`
//! decoders via `resolve`.
//!
//! Members are fluid-kind tick ids, not vanilla mask bits: a mod
//! fluid's `FluidKind::mask` is 0, so a mask set silently dropped
//! every mod fluid from entries, tags, `any` and `not` alike.
use super::{DecodeError, density::identifier};
use crate::{
    fluid::{FluidKind, FluidStateTable},
    registry::{BlockRegistry, BlockStateId},
};
use std::{collections::BTreeMap, sync::Arc};
#[derive(Clone)]
pub struct FluidPredicateBindings {
    table: Arc<FluidStateTable>,
    // Shared like `table`: bindings are cloned per feature region
    // (`feature_region::with_block_bindings`), and the resolved tag
    // map is immutable after binding, so a clone must not deep-copy
    // every tag key and member set. Entries are sorted by canonical
    // key in one contiguous slice (members likewise sorted unique
    // tick ids, like `BoundFluidSet::kinds`): `state_matches_tag`
    // is asked per position, so lookup binary-searches the slice
    // instead of chasing `BTreeMap` nodes, and a bare Bedrock
    // spelling (`water`) compares against the virtual
    // `minecraft:water` key in place, with no canonicalizing
    // allocation and no failed tree walks before it.
    tags: Arc<[(String, Box<[u32]>)]>,
}
impl FluidPredicateBindings {
    pub fn new(registry: &BlockRegistry) -> Result<Self, DecodeError> {
        Ok(Self {
            table: Arc::new(
                FluidStateTable::new(registry).map_err(|e| DecodeError::Registry(e.to_string()))?,
            ),
            tags: Arc::default(),
        })
    }
    pub fn with_resolved_tags(
        mut self,
        tags: &BTreeMap<String, Vec<String>>,
    ) -> Result<Self, DecodeError> {
        let mut resolved = BTreeMap::new();
        for (tag, names) in tags {
            let mut members = names
                .iter()
                .map(|name| Ok(fluid(name)?.tick_id()))
                .collect::<Result<Vec<_>, DecodeError>>()?;
            members.sort_unstable();
            members.dedup();
            if resolved
                .insert(canonical_tag(tag)?, members.into_boxed_slice())
                .is_some()
            {
                return Err(DecodeError::Field("duplicate fluid tag"));
            }
        }
        // `BTreeMap` iteration is key-sorted, which is the order
        // `tag_members` binary-searches.
        self.tags = Arc::from(
            resolved
                .into_iter()
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        );
        Ok(self)
    }
    pub(crate) fn table(&self) -> &Arc<FluidStateTable> {
        &self.table
    }
    pub fn state(&self, block: BlockStateId) -> Option<crate::fluid::FluidState> {
        self.table.get(block)
    }
    /// The one tag lookup: reads the stored members for a query
    /// spelling. `None` for an invalid spelling or a tag that was
    /// not resolved at bind time (missing tag = no members, as for
    /// a native tag-key membership query).
    fn tag_members(&self, tag: &str) -> Option<&[u32]> {
        // Hot path (`feature_region::water_at` asks per position,
        // Bedrock callers spell tags bare): dispatch on the spelling
        // alone and run exactly one binary search, with no
        // canonicalizing allocation. Stored keys are canonical by
        // construction, and `canonical_tag` can only name the
        // explicit spelling itself or `minecraft:<path>` for a bare
        // (`water`) / empty-namespace (`:water`) one, so searching
        // that one key is the whole verdict: a hit is a valid stored
        // key, and a miss -- missing tag or invalid spelling alike --
        // has no members. The previous form searched the exact key
        // first (a guaranteed miss for bare spellings, which carry
        // no `:` for a canonical key to match), then the virtual
        // key, then allocated the canonical string and searched a
        // third time for a key an earlier search had already ruled
        // out, through a `dyn Fn` comparator besides.
        let bare = tag.strip_prefix('#').unwrap_or(tag);
        let path = match bare.split_once(':') {
            Some(("", path)) => Some(path),
            Some(_) => None,
            None => Some(bare),
        };
        let found = match path {
            // Compare each stored key against the virtual
            // `minecraft:<path>` byte stream (`str` order is byte
            // order) instead of building that string.
            Some(path) if !path.is_empty() => self.tags.binary_search_by(|(stored, _)| {
                stored
                    .bytes()
                    .cmp(b"minecraft:".iter().copied().chain(path.bytes()))
            }),
            Some(_) => return None,
            None => self
                .tags
                .binary_search_by(|(stored, _)| stored.as_str().cmp(bare)),
        };
        found.ok().map(|index| &*self.tags[index].1)
    }
    /// Missing tags have no members, as for a native tag-key membership query.
    /// Bare (`water`), empty-namespace (`:water`) and `#`-prefixed
    /// spellings mean the canonical `minecraft:water` tag.
    pub fn state_matches_tag(&self, block: BlockStateId, tag: &str) -> bool {
        self.table.get(block).is_some_and(|state| {
            self.tag_members(tag).is_some_and(|members| {
                members.binary_search(&state.kind().tick_id()).is_ok()
            })
        })
    }
    /// A fluid holder set in any form `crate::holder_set` reads.
    pub fn resolve(&self, json: &str) -> Result<BoundFluidSet, DecodeError> {
        let set: serde_json::Value = serde_json::from_str(json)?;
        // The cap counts every list element at any nesting depth:
        // counting only a top-level list let `neoforge:or`/`and`
        // values (or a nested list) carry an unbounded holder set
        // past it, allocating per element in `holder_set::resolve`.
        // Expansions count too: each `neoforge:any`/`not` occurrence
        // materializes the whole fluid universe there and each
        // `#tag` its members, so a short list repeating either one
        // allocated far past the cap while naming few distinct
        // kinds. Accounting stays conservative over the whole JSON,
        // as the list counting already was. Object fields count too:
        // charging only lists and expansions let an object carrying
        // unbounded ignored fields (each holding a container) grow
        // the traversal stack and walk far past the cap untouched.
        // A node's charge is also settled before its children are
        // queued, so an over-cap list is refused before the stack
        // allocates room for every element it was meant to bound.
        let mut budget = 8192usize;
        let mut universe = None;
        let mut stack = vec![&set];
        while let Some(value) = stack.pop() {
            let charge = match value {
                serde_json::Value::Array(names) => names.len(),
                serde_json::Value::Object(fields) => {
                    fields.len()
                        + match fields.get("type").and_then(serde_json::Value::as_str) {
                            Some("neoforge:any" | "neoforge:not") => {
                                *universe.get_or_insert_with(|| {
                                    FluidKind::ALL.len() + 2 * crate::fluid::mod_fluids().len()
                                })
                            }
                            _ => 0,
                        }
                }
                serde_json::Value::String(name) => name
                    .strip_prefix('#')
                    .and_then(|tag| self.tag_members(tag))
                    .map_or(0, |members| members.len()),
                _ => 0,
            };
            budget = budget
                .checked_sub(charge)
                .ok_or(DecodeError::Field("fluid holder list"))?;
            // Only children that can charge or contain a charge are
            // queued: a plain id string, number, bool or null costs
            // nothing and holds nothing, so pushing it only grew the
            // stack (a full-cap list queued 8192 dead entries).
            let chargeable = |child: &serde_json::Value| match child {
                serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
                serde_json::Value::String(name) => name.starts_with('#'),
                _ => false,
            };
            match value {
                serde_json::Value::Array(names) => {
                    stack.extend(names.iter().filter(|child| chargeable(*child)))
                }
                serde_json::Value::Object(fields) => {
                    stack.extend(fields.values().filter(|child| chargeable(*child)))
                }
                _ => {}
            }
        }
        let mut kinds = crate::holder_set::resolve(&set, self).map_err(DecodeError::Registry)?;
        kinds.sort_unstable();
        kinds.dedup();
        Ok(BoundFluidSet {
            table: self.table.clone(),
            kinds: Arc::from(kinds),
        })
    }
}
/// Members are fluid-kind tick ids (vanilla and mod alike), so
/// `any`/`not` range over the whole fluid registry.
impl crate::holder_set::HolderLookup for FluidPredicateBindings {
    type Id = u32;
    fn what(&self) -> &str {
        "fluid"
    }
    fn entry(&self, id: &str) -> Result<Vec<u32>, String> {
        fluid(id)
            .map(|kind| vec![kind.tick_id()])
            .map_err(|e| e.to_string())
    }
    fn tag(&self, tag: &str) -> Result<Vec<u32>, String> {
        let canonical = canonical_tag(tag).map_err(|e| e.to_string())?;
        self.tag_members(&canonical)
            .map(|members| members.iter().copied().collect())
            .ok_or_else(|| format!("unknown fluid tag {canonical}"))
    }
    fn all(&self) -> Result<Vec<u32>, String> {
        Ok(FluidKind::ALL
            .into_iter()
            .map(FluidKind::tick_id)
            .chain(crate::fluid::mod_fluids().into_iter().flat_map(|(id, _)| {
                [FluidKind::Mod(id).tick_id(), FluidKind::ModFlowing(id).tick_id()]
            }))
            .collect())
    }
}
/// Single owner of fluid-tag spelling: one optional leading `#`, then
/// the shared identifier rules (missing/empty namespace = `minecraft:`).
/// The path must be nonempty, as for a fluid name below: the plain
/// tag identifier accepts an empty path, so `""` and `"#"` bound a
/// phantom `minecraft:` tag that `state_matches_tag` then matched,
/// while the holder-set reader refuses that same empty name.
fn canonical_tag(tag: &str) -> Result<String, DecodeError> {
    let bare = tag.strip_prefix('#').unwrap_or(tag);
    // Enforced here, not left to `identifier`: `""`, `"#"`, `":"`
    // and `"minecraft:"` all name an empty path.
    if bare.is_empty() || bare.ends_with(':') {
        return Err(DecodeError::Field("empty fluid tag"));
    }
    identifier(bare)
}
fn fluid(name: &str) -> Result<FluidKind, DecodeError> {
    FluidKind::from_name(&identifier(name)?)
        .ok_or_else(|| DecodeError::Registry(format!("unknown fluid {name}")))
}

/// A fluid-kind set over one shared immutable state table. Membership needs
/// one indexed lookup and avoids allocating large sets of equivalent states.
#[derive(Clone, Debug)]
pub struct BoundFluidSet {
    table: Arc<FluidStateTable>,
    // Sorted unique tick ids in one shared slice, like the
    // `Arc<BTreeSet>` sets beside `MatchingFluids` in
    // `BlockPredicate`: that predicate derives `Clone`, so cloning
    // it must not deep-copy a BTree node per kind, and `contains`
    // (asked per position) binary-searches contiguous ids instead
    // of chasing tree nodes.
    kinds: Arc<[u32]>,
}
impl BoundFluidSet {
    pub fn contains(&self, state: BlockStateId) -> bool {
        self.table.get(state).is_some_and(|value| {
            self.kinds.binary_search(&value.kind().tick_id()).is_ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::nbt::Tag;

    fn bindings() -> FluidPredicateBindings {
        let plain = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![plain("minecraft:air"), plain("minecraft:water")]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:water", Tag::Int(1)),
                ]),
            ),
        ]))
        .expect("minimal fluid registry");
        FluidPredicateBindings::new(&registry)
            .expect("bindings")
            .with_resolved_tags(&BTreeMap::from([(
                // Bedrock spelling at bind time stores canonical.
                "#water".to_string(),
                vec!["water".to_string(), "flowing_water".to_string()],
            )]))
            .expect("tags")
    }

    #[test]
    fn tag_spellings_share_one_canonical_key() {
        let bindings = bindings();
        let water = BlockStateId(1);
        for tag in ["minecraft:water", "water", ":water", "#water", "#minecraft:water"] {
            assert!(bindings.state_matches_tag(water, tag), "{tag}");
            let holder = if tag.starts_with('#') {
                format!("\"{tag}\"")
            } else {
                format!("\"#{tag}\"")
            };
            assert!(
                bindings.resolve(&holder).expect("holder tag").contains(water),
                "{holder}"
            );
        }
        // Foreign namespaces and invalid spellings are never guessed.
        assert!(!bindings.state_matches_tag(water, "custom:water"));
        assert!(!bindings.state_matches_tag(water, "##water"));
        assert!(!bindings.state_matches_tag(water, "minecraft:lava"));
        assert!(!bindings.state_matches_tag(BlockStateId(0), "water"));
    }

    #[test]
    fn mod_fluids_are_holder_set_members() {
        // A mod kind's vanilla mask is 0; entries, tags, `any` and
        // `not` must still see it (and its flowing form distinctly).
        crate::fluid::register_mod_fluid(crate::fluid::ModFluidType {
            id: "fluid_predicate_test:oil".into(),
            flowing_id: "fluid_predicate_test:flowing_oil".into(),
            bucket: None,
            rules: crate::fluid::ModFluidRules {
                tick_delay: 20,
                drop_off: 2,
                slope_find_distance: 2,
                converts_to_source: false,
            },
        })
        .expect("register oil");
        let plain = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    plain("minecraft:air"),
                    plain("fluid_predicate_test:oil"),
                    plain("fluid_predicate_test:flowing_oil"),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("fluid_predicate_test:oil", Tag::Int(1)),
                    ("fluid_predicate_test:flowing_oil", Tag::Int(2)),
                ]),
            ),
        ]))
        .expect("mod fluid registry");
        let bindings = FluidPredicateBindings::new(&registry)
            .expect("bindings")
            .with_resolved_tags(&BTreeMap::from([(
                "fluid_predicate_test:oils".to_string(),
                vec!["fluid_predicate_test:oil".to_string()],
            )]))
            .expect("tags");
        let (oil, flowing) = (BlockStateId(1), BlockStateId(2));
        assert!(bindings.state_matches_tag(oil, "#fluid_predicate_test:oils"));
        assert!(!bindings.state_matches_tag(flowing, "#fluid_predicate_test:oils"));
        assert!(bindings
            .resolve(r#""fluid_predicate_test:flowing_oil""#)
            .expect("entry")
            .contains(flowing));
        assert!(bindings
            .resolve(r#"{"type":"neoforge:any"}"#)
            .expect("any")
            .contains(oil));
        assert!(bindings
            .resolve(r#"{"type":"neoforge:not","value":"minecraft:empty"}"#)
            .expect("not empty")
            .contains(oil));
        assert!(!bindings
            .resolve(r#"{"type":"neoforge:not","value":"fluid_predicate_test:oil"}"#)
            .expect("not oil")
            .contains(oil));
    }

    #[test]
    fn nested_holder_lists_share_the_size_cap() {
        let bindings = bindings();
        // 8193 entries nested under a combinator: over the cap even
        // though no top-level list is present to count.
        let entries = vec!["\"minecraft:water\""; 8193].join(",");
        let nested = format!("{{\"type\":\"neoforge:or\",\"values\":[[{entries}]]}}");
        assert!(bindings.resolve(&nested).is_err());
        // The same nesting shape under the cap still resolves.
        let small = r#"{"type":"neoforge:or","values":[["minecraft:water"]]}"#;
        assert!(bindings.resolve(small).expect("nested").contains(BlockStateId(1)));
    }

    #[test]
    fn expanded_holder_sets_share_the_size_cap() {
        let bindings = bindings();
        // 2000 `any` objects: the list itself is under the cap, but
        // each occurrence expands to at least the five vanilla kinds
        // in `holder_set::resolve`, past it in total.
        let anys = vec![r#"{"type":"neoforge:any"}"#; 2000].join(",");
        let repeated_any = format!("{{\"type\":\"neoforge:or\",\"values\":[{anys}]}}");
        assert!(bindings.resolve(&repeated_any).is_err());
        // Likewise 5000 repeats of a two-member tag.
        let tags = vec!["\"#water\""; 5000].join(",");
        assert!(bindings.resolve(&format!("[{tags}]")).is_err());
        // The same shapes at ordinary size still resolve.
        let small = r#"{"type":"neoforge:or","values":[{"type":"neoforge:any"},{"type":"neoforge:any"}]}"#;
        assert!(bindings
            .resolve(small)
            .expect("small any")
            .contains(BlockStateId(1)));
        assert!(bindings
            .resolve(r##"["#water","#water"]"##)
            .expect("small tags")
            .contains(BlockStateId(1)));
    }

    #[test]
    fn object_fields_share_the_size_cap() {
        let bindings = bindings();
        // Ignored extra fields are free in `holder_set::resolve`, so
        // an `any` object padded with thousands of them resolved
        // while the accounting walk queued and visited every field
        // past the cap the list forms already obey.
        let padding = (0..9000)
            .map(|i| format!("\"f{i}\":0"))
            .collect::<Vec<_>>()
            .join(",");
        let padded = format!("{{\"type\":\"neoforge:any\",{padding}}}");
        assert!(bindings.resolve(&padded).is_err());
        // Ordinary extra fields still resolve, and a flat list at
        // exactly the cap is still admitted (the charge is settled
        // before queueing, not tightened for lists).
        let small = r#"{"type":"neoforge:any","comment":"dry land"}"#;
        assert!(bindings
            .resolve(small)
            .expect("small any")
            .contains(BlockStateId(1)));
        let at_cap = format!("[{}]", vec!["\"minecraft:water\""; 8192].join(","));
        assert!(bindings
            .resolve(&at_cap)
            .expect("at cap")
            .contains(BlockStateId(1)));
    }

    #[test]
    fn bare_spelling_resolves_minecraft_tag_not_a_suffix() {
        // The allocation-free bare lookup compares against the
        // virtual `minecraft:<path>` key: with both namespaces
        // bound, bare/`:`/`#:` spellings must land on the
        // `minecraft:` entry (never a same-suffix foreign tag),
        // and with only the foreign tag bound they must miss.
        let both = bindings()
            .with_resolved_tags(&BTreeMap::from([
                ("custom:water".to_string(), vec!["flowing_water".to_string()]),
                ("minecraft:water".to_string(), vec!["water".to_string()]),
            ]))
            .expect("both namespaces");
        assert!(both.tags.windows(2).all(|pair| pair[0].0 < pair[1].0));
        let canonical = both.tag_members("minecraft:water").expect("canonical");
        for tag in ["water", ":water", "#water", "#:water", "#minecraft:water"] {
            assert_eq!(both.tag_members(tag), Some(canonical), "{tag}");
            assert!(both.state_matches_tag(BlockStateId(1), tag), "{tag}");
        }
        assert_ne!(both.tag_members("custom:water"), Some(canonical));
        let foreign_only = bindings()
            .with_resolved_tags(&BTreeMap::from([(
                "custom:water".to_string(),
                vec!["water".to_string()],
            )]))
            .expect("foreign only");
        assert_eq!(foreign_only.tag_members("water"), None);
        assert!(!foreign_only.state_matches_tag(BlockStateId(1), "water"));
        assert!(foreign_only.state_matches_tag(BlockStateId(1), "custom:water"));
    }

    #[test]
    fn duplicate_tag_spellings_are_refused() {
        let bindings = bindings();
        let tags = BTreeMap::from([
            ("water".to_string(), vec!["water".to_string()]),
            ("#minecraft:water".to_string(), vec!["water".to_string()]),
        ]);
        assert!(bindings.with_resolved_tags(&tags).is_err());
    }

    #[test]
    fn empty_tag_spelling_never_binds_or_matches() {
        // `""`/`"#"` canonicalized to the phantom `minecraft:` tag
        // (empty path), so binding stored it and an empty query then
        // matched water, even though a holder set refuses `"#"`.
        for tag in ["", "#", ":", "#:", "minecraft:"] {
            let tags = BTreeMap::from([(tag.to_string(), vec!["water".to_string()])]);
            assert!(bindings().with_resolved_tags(&tags).is_err(), "{tag:?}");
        }
        let bindings = bindings();
        for tag in ["", "#", "minecraft:", ":"] {
            assert!(!bindings.state_matches_tag(BlockStateId(1), tag), "{tag:?}");
        }
        assert!(bindings.resolve(r##""#""##).is_err());
        // Ordinary spellings still bind and match.
        assert!(bindings.state_matches_tag(BlockStateId(1), "#water"));
    }

    #[test]
    fn tag_lookup_misses_never_guess_a_canonical_key() {
        // Lookup dispatches on the spelling alone (explicit = exact
        // key, bare/empty-namespace = virtual `minecraft:` key) with
        // no canonicalizing fallback search: every spelling whose
        // canonical form is a different, missing or invalid tag must
        // still miss, while the bound tag hits through each form.
        let bindings = bindings();
        for tag in [
            "minecraft:lava",
            "custom:water",
            "water:extra",
            "a:b:c",
            ":water:extra",
            "..:water",
            "Water",
            "##water",
            "minecraft:",
            ":",
            "#:",
            "",
            "#",
        ] {
            assert_eq!(bindings.tag_members(tag), None, "{tag:?}");
            assert!(!bindings.state_matches_tag(BlockStateId(1), tag), "{tag:?}");
        }
        let members = bindings.tag_members("minecraft:water").expect("bound");
        for tag in ["water", ":water", "#water", "#:water"] {
            assert_eq!(bindings.tag_members(tag), Some(members), "{tag}");
        }
    }

    #[test]
    fn cloned_bindings_share_resolved_tags() {
        // Per-region clones share the immutable tag map instead of
        // deep-copying it; rebinding a clone leaves the original's
        // tags (and its water membership) untouched.
        let bindings = bindings();
        let cloned = bindings.clone();
        assert!(Arc::ptr_eq(&bindings.tags, &cloned.tags));
        let rebound = cloned
            .with_resolved_tags(&BTreeMap::new())
            .expect("rebind empty tags");
        assert!(!rebound.state_matches_tag(BlockStateId(1), "water"));
        assert!(bindings.state_matches_tag(BlockStateId(1), "water"));
    }

    #[test]
    fn tag_members_are_a_sorted_unique_slice() {
        // Membership binary-searches the stored slice, so binding a
        // tag whose written list repeats and reorders entries must
        // still store strictly sorted unique tick ids, and both
        // members must match through every spelling.
        let bindings = bindings()
            .with_resolved_tags(&BTreeMap::from([(
                "water".to_string(),
                vec![
                    "flowing_water".to_string(),
                    "water".to_string(),
                    "water".to_string(),
                ],
            )]))
            .expect("rebind water tag");
        let members = bindings.tag_members("minecraft:water").expect("members");
        assert_eq!(members.len(), 2);
        assert!(members.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(bindings.state_matches_tag(BlockStateId(1), "#water"));
        assert!(bindings
            .resolve(r##""#minecraft:water""##)
            .expect("holder tag")
            .contains(BlockStateId(1)));
        assert!(!bindings.state_matches_tag(BlockStateId(0), "water"));
    }

    #[test]
    fn cloned_bound_fluid_set_shares_sorted_kinds() {
        // `BlockPredicate::MatchingFluids` clones this set with the
        // predicate; the clone must share the kind slice (not
        // deep-copy a tree node per kind), and the slice stays
        // strictly sorted for `contains`' binary search even when
        // the written list repeats and reorders entries.
        let bindings = bindings();
        let set = bindings
            .resolve(r#"["flowing_water","water","water"]"#)
            .expect("fluid set");
        assert_eq!(set.kinds.len(), 2);
        assert!(set.kinds.windows(2).all(|pair| pair[0] < pair[1]));
        let cloned = set.clone();
        assert!(Arc::ptr_eq(&set.kinds, &cloned.kinds));
        assert!(cloned.contains(BlockStateId(1)));
        assert!(!cloned.contains(BlockStateId(0)));
        let empty = bindings.resolve("[]").expect("empty set");
        assert!(empty.kinds.is_empty());
        assert!(!empty.contains(BlockStateId(1)));
    }
}

//! Immutable biome identities and resolved holder sets for world predicates.
use super::{DecodeError, biome::BiomeId, density::identifier};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
pub struct BiomePredicateBindings {
    names: BTreeMap<String, BiomeId>,
    tags: BTreeMap<String, Arc<BTreeSet<BiomeId>>>,
    /// Suffix index of the bound `minecraft:has_structure/…` and
    /// `minecraft:has_feature/…` tags (in that order), sharing the
    /// same `Arc` sets as `tags`: a bare or default-namespace family
    /// lookup (`village_plains`, `:village_plains`) borrows its
    /// suffix instead of allocating the canonical tag string per
    /// query. A miss falls back to the canonical lookup, so unknown
    /// and invalid spellings keep their exact errors.
    family_index: [BTreeMap<String, Arc<BTreeSet<BiomeId>>>; 2],
    /// Base temperature and downfall (humidity) per biome, bound by
    /// [`Self::with_climate`]; empty until the caller binds them.
    climate: BTreeMap<BiomeId, (f32, f32)>,
    /// Whether [`Self::with_climate`] bound the climate map. Kept apart
    /// from `climate.is_empty()`: an empty registry binds an empty map,
    /// and its climate selector must answer the empty set, not the
    /// "not bound" error an unbound registry gets.
    climate_bound: bool,
}
impl BiomePredicateBindings {
    /// IDs must belong to the same registry snapshot as the world's biome query.
    pub fn new(
        names: &BTreeMap<String, BiomeId>,
        tags: &BTreeMap<String, Vec<String>>,
    ) -> Result<Self, DecodeError> {
        let mut canonical = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for (name, id) in names {
            if canonical.insert(identifier(name)?, *id).is_some() || !ids.insert(*id) {
                return Err(DecodeError::Field("duplicate predicate biome identity"));
            }
        }
        let mut bound_tags = BTreeMap::new();
        for (name, entries) in tags {
            let values = entries
                .iter()
                .map(|entry| match canonical.get(entry.as_str()) {
                    // Stored keys are canonical by construction, so an
                    // exact hit is the biome `identifier(entry)` would
                    // name, without parsing or allocating per entry
                    // (tag files spell their members canonically).
                    // Every other spelling still canonicalises below,
                    // keeping its invalid/unknown error.
                    Some(id) => Ok(*id),
                    None => canonical
                        .get(&identifier(entry)?)
                        .copied()
                        .ok_or_else(|| DecodeError::Registry(format!("unknown biome {entry}"))),
                })
                .collect::<Result<BTreeSet<_>, _>>()?;
            if bound_tags
                .insert(super::tags::identifier(name)?, Arc::new(values))
                .is_some()
            {
                return Err(DecodeError::Field("duplicate predicate biome tag"));
            }
        }
        let mut family_index: [BTreeMap<String, Arc<BTreeSet<BiomeId>>>; 2] =
            [BTreeMap::new(), BTreeMap::new()];
        for (tag, set) in &bound_tags {
            if let Some(suffix) = tag.strip_prefix("minecraft:has_structure/") {
                family_index[0].insert(suffix.to_string(), Arc::clone(set));
            } else if let Some(suffix) = tag.strip_prefix("minecraft:has_feature/") {
                family_index[1].insert(suffix.to_string(), Arc::clone(set));
            }
        }
        Ok(Self {
            names: canonical,
            tags: bound_tags,
            family_index,
            climate: BTreeMap::new(),
            climate_bound: false,
        })
    }
    /// Bind every biome's base temperature and downfall (humidity), the
    /// values Horizon's `horizon:climate` selector ranges over. Coverage
    /// must be exactly the bound registry: a missing, unknown, repeated or
    /// non-finite entry is an error, never a silently unmatched biome.
    pub fn with_climate(
        mut self,
        climate: impl IntoIterator<
            Item = (BiomeId, super::biome_temperature::BiomeTemperatureSettings),
        >,
    ) -> Result<Self, DecodeError> {
        let known: BTreeSet<BiomeId> = self.names.values().copied().collect();
        for (id, settings) in climate {
            if !known.contains(&id)
                || !settings.base_temperature.is_finite()
                || !settings.downfall.is_finite()
                || self
                    .climate
                    .insert(id, (settings.base_temperature, settings.downfall))
                    .is_some()
            {
                return Err(DecodeError::Field("predicate biome climate"));
            }
        }
        if self.climate.len() != known.len() {
            return Err(DecodeError::Field("predicate biome climate"));
        }
        self.climate_bound = true;
        Ok(self)
    }
    /// A biome holder set in any form `crate::holder_set` reads; a plain
    /// `#tag` shares the bound tag's set.
    pub fn resolve(&self, json: &str) -> Result<Arc<BTreeSet<BiomeId>>, DecodeError> {
        let set: serde_json::Value = serde_json::from_str(json)?;
        if let Some(tag) = set.as_str().and_then(|name| name.strip_prefix('#')) {
            return self.bound_tag(tag);
        }
        // One scan for a nested climate selector, threaded down below:
        // rescanning the whole subtree at every combinator level made a
        // deeply nested predicate quadratic in its depth.
        self.resolve_value(&set, contains_climate(&set))
            .map(Arc::new)
    }
    /// A holder set with Horizon's `horizon:climate` temperature/downfall
    /// (humidity) range selector allowed wherever a biome set may nest:
    /// alone, or inside NeoForge `and`/`or`/`not`. Every other form is the
    /// shared holder-set decoder's. `climate_beneath` is the entry scan's
    /// verdict for the whole set, passed down unchanged.
    fn resolve_value(
        &self,
        set: &serde_json::Value,
        climate_beneath: bool,
    ) -> Result<BTreeSet<BiomeId>, DecodeError> {
        if let Some(object) = set.as_object() {
            let kind = object.get("type").and_then(serde_json::Value::as_str);
            match kind {
                Some("horizon:climate") => return self.climate_set(object),
                // A set with no climate selector anywhere is the shared
                // holder-set decoder's alone (one output owner); this
                // layer only walks combinators when the entry scan found
                // a climate selector the shared decoder cannot read.
                // Plain combinators nested beneath such an ancestor fold
                // here with the same membership and the same guards, so
                // a malformed shape still falls through to the shared
                // decoder's refusal below instead of resolving.
                // Dispatch is by full id, as in `crate::holder_set`: a
                // bare `and`/`or`/`not` is `minecraft:and` etc., not
                // NeoForge's, so it must not start resolving just
                // because a climate selector sits beneath it. A stray
                // field from another combinator (`value` on and/or,
                // `values` on not) likewise falls through to the shared
                // decoder, which refuses it instead of silently
                // dropping the member it names.
                Some("neoforge:and" | "neoforge:or")
                    if climate_beneath
                        && object.get("values").is_some_and(serde_json::Value::is_array)
                        && !object.contains_key("value") =>
                {
                    let values = object["values"].as_array().unwrap();
                    let mut sets = values
                        .iter()
                        .map(|value| self.resolve_value(value, climate_beneath));
                    let mut out = match sets.next() {
                        Some(first) => first?,
                        // Empty `and`/`or` hold no biome: a holder set
                        // materialises its members (NeoForge
                        // `AndHolderSet.createSet` on no components is
                        // the empty set), unlike a boolean `and`
                        // condition's vacuous `allMatch`. Same answer
                        // as the shared `holder_set` decoder.
                        None => BTreeSet::new(),
                    };
                    let is_or = kind == Some("neoforge:or");
                    for set in sets {
                        // Every member still resolves (its errors must
                        // propagate even once the fold is already empty
                        // or full); only the set algebra iterates the
                        // smaller side: a union inserts the smaller set
                        // into the larger, an intersection walks the
                        // smaller set against the larger.
                        let mut set = set?;
                        if is_or {
                            if set.len() > out.len() {
                                std::mem::swap(&mut out, &mut set);
                            }
                            out.extend(set);
                        } else if set.len() < out.len() {
                            let intersection =
                                set.into_iter().filter(|id| out.contains(id)).collect();
                            out = intersection;
                        } else {
                            out.retain(|id| set.contains(id));
                        }
                    }
                    return Ok(out);
                }
                Some("neoforge:not")
                    if climate_beneath
                        && object.contains_key("value")
                        && !object.contains_key("values") =>
                {
                    let inner = self.resolve_value(&object["value"], climate_beneath)?;
                    return Ok(self
                        .names
                        .values()
                        .copied()
                        .filter(|id| !inner.contains(id))
                        .collect());
                }
                _ => {}
            }
        }
        crate::holder_set::resolve(set, self)
            .map(|ids| ids.into_iter().collect())
            .map_err(DecodeError::Registry)
    }
    /// The biomes whose base temperature and downfall (humidity, also
    /// spelled `humidity`) lie in the selector's inclusive ranges, as
    /// Horizon reads `horizon:climate`: at least one range, each with a
    /// `min` and/or `max`, no other fields, `min <= max`.
    fn climate_set(
        &self,
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<BTreeSet<BiomeId>, DecodeError> {
        if !self.climate_bound {
            return Err(DecodeError::Registry(
                "biome climate data is not bound".into(),
            ));
        }
        if object.contains_key("downfall") && object.contains_key("humidity") {
            return Err(DecodeError::Field("climate downfall"));
        }
        let mut ranges = [None, None];
        for (key, range) in object {
            let slot = match key.as_str() {
                "type" => continue,
                "temperature" => &mut ranges[0],
                "downfall" | "humidity" => &mut ranges[1],
                _ => return Err(DecodeError::Field("climate")),
            };
            let bounds = range
                .as_object()
                .ok_or(DecodeError::Field("climate range"))?;
            let mut parsed = (None, None);
            for (bound, value) in bounds {
                let slot = match bound.as_str() {
                    "min" => &mut parsed.0,
                    "max" => &mut parsed.1,
                    _ => return Err(DecodeError::Field("climate range")),
                };
                *slot = Some(
                    value
                        .as_f64()
                        .filter(|value| value.is_finite())
                        .ok_or(DecodeError::Field("climate range"))?,
                );
            }
            if parsed == (None, None)
                || matches!(parsed, (Some(min), Some(max)) if min > max)
            {
                return Err(DecodeError::Field("climate range"));
            }
            *slot = Some(parsed);
        }
        if ranges == [None, None] {
            return Err(DecodeError::Field("climate"));
        }
        // Cast the bounds into the biomes' `f32` domain once, not
        // once per biome in the filter below; the comparison (and
        // its exact-decimal behaviour) is unchanged.
        let ranges = ranges.map(|range| {
            range.map(|(min, max)| (min.map(|min| min as f32), max.map(|max| max as f32)))
        });
        Ok(self
            .climate
            .iter()
            .filter(|(_, (temperature, downfall))| {
                // Biome climate values are `f32` (vanilla's float fields,
                // as bound by `with_climate`), so the decimal bounds are
                // compared in that domain: widening the value to `f64`
                // instead made an exact selector miss its own biome
                // (`0.8f32` widens past the `0.8` bound, so plains fell
                // out of `{"min":0.8,"max":0.8}`), where Horizon, reading
                // both sides from the biome JSON, selects it.
                [*temperature, *downfall]
                    .into_iter()
                    .zip(ranges)
                    .all(|(value, range)| {
                        range.is_none_or(|(min, max)| {
                            min.is_none_or(|min| value >= min)
                                && max.is_none_or(|max| value <= max)
                        })
                    })
            })
            .map(|(id, _)| *id)
            .collect())
    }
    /// The bound `#minecraft:has_structure/<name>` biome set (the holder
    /// set a structure's `biomes` field names). `name` may be the bare
    /// suffix (`village_plains`), `has_structure/village_plains`, the
    /// full tag (`#minecraft:has_structure/village_plains`), or a
    /// namespaced suffix (`example:village_plains`, `:village_plains`
    /// for the default namespace); another namespace's
    /// `has_structure/…` tag is honoured as written. An unbound tag is
    /// an error, never an empty set.
    pub fn has_structure_set(
        &self,
        name: &str,
    ) -> Result<Arc<BTreeSet<BiomeId>>, DecodeError> {
        self.family_set("has_structure", name)
    }
    /// Whether `biome` is in `#minecraft:has_structure/<name>`.
    pub fn has_structure(&self, name: &str, biome: BiomeId) -> Result<bool, DecodeError> {
        self.family_contains("has_structure", name, biome)
    }
    /// The bound `#minecraft:has_feature/<name>` biome set, the feature
    /// counterpart of [`Self::has_structure_set`]; same name forms.
    pub fn has_feature_set(&self, name: &str) -> Result<Arc<BTreeSet<BiomeId>>, DecodeError> {
        self.family_set("has_feature", name)
    }
    /// Whether `biome` is in `#minecraft:has_feature/<name>`.
    pub fn has_feature(&self, name: &str, biome: BiomeId) -> Result<bool, DecodeError> {
        self.family_contains("has_feature", name, biome)
    }
    /// The one family-tag lookup both families share, so their name
    /// forms and error behaviour cannot drift apart.
    fn family_set(
        &self,
        family: &str,
        name: &str,
    ) -> Result<Arc<BTreeSet<BiomeId>>, DecodeError> {
        self.family_ref(family, name).cloned()
    }
    fn family_contains(
        &self,
        family: &str,
        name: &str,
        biome: BiomeId,
    ) -> Result<bool, DecodeError> {
        // Membership only: borrow the bound set instead of cloning
        // its `Arc` (an atomic refcount round-trip per query).
        Ok(self.family_ref(family, name)?.contains(&biome))
    }
    /// The bound family set for `name`: the suffix index answers
    /// bare/default-namespace spellings with no allocation, and
    /// every other spelling (another namespace, an unknown or
    /// invalid name) takes the canonical `family_tag` lookup, so
    /// its result and errors are exactly what they were.
    fn family_ref(
        &self,
        family: &str,
        name: &str,
    ) -> Result<&Arc<BTreeSet<BiomeId>>, DecodeError> {
        if let Some(set) = self.minecraft_family_set(family, name) {
            return Ok(set);
        }
        self.bound_tag_ref(&family_tag(family, name))
    }
    fn minecraft_family_set(
        &self,
        family: &str,
        name: &str,
    ) -> Option<&Arc<BTreeSet<BiomeId>>> {
        let index = match family {
            "has_structure" => &self.family_index[0],
            "has_feature" => &self.family_index[1],
            _ => return None,
        };
        let name = name.strip_prefix('#').unwrap_or(name);
        // The suffix `family_tag` would place after
        // `minecraft:<family>/`, borrowed from `name` itself.
        let suffix = if let Some((namespace, path)) = name.split_once(':') {
            if !namespace.is_empty() && namespace != "minecraft" {
                return None;
            }
            path.strip_prefix(family)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(path)
        } else {
            name.strip_prefix(family)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(name)
        };
        index.get(suffix)
    }
    fn bound_tag(&self, tag: &str) -> Result<Arc<BTreeSet<BiomeId>>, DecodeError> {
        self.bound_tag_ref(tag).cloned()
    }
    fn bound_tag_ref(&self, tag: &str) -> Result<&Arc<BTreeSet<BiomeId>>, DecodeError> {
        // Exact canonical key first (the form data files and
        // `family_tag`'s borrowed result already carry): stored keys
        // are canonical by construction, so a hit is the tag
        // `identifier(tag)` would name, with no parse or allocation
        // per lookup. Bare/invalid spellings still funnel through
        // the identifier check below, errors unchanged.
        if let Some(set) = self.tags.get(tag) {
            return Ok(set);
        }
        self.tags
            .get(&super::tags::identifier(tag)?)
            .ok_or_else(|| DecodeError::Registry(format!("unknown biome tag {tag}")))
    }
    fn biome(&self, name: &str) -> Result<BiomeId, DecodeError> {
        if let Some(id) = self.names.get(name) {
            return Ok(*id);
        }
        self.names
            .get(&identifier(name)?)
            .copied()
            .ok_or_else(|| DecodeError::Registry(format!("unknown biome {name}")))
    }
}

/// Whether a holder set names a `horizon:climate` selector anywhere
/// beneath it (through `values`/`value` nesting). Scanned once at
/// `resolve` entry and threaded down, never rescanned per combinator
/// level; a set without one is `crate::holder_set`'s alone, so the
/// two never both own a plain `and`/`or`/`not` set.
fn contains_climate(set: &serde_json::Value) -> bool {
    match set {
        // Only the combinator fields are walked: a climate selector
        // buried in an unrelated extra field is not a nested holder
        // set (the shared decoder ignores such fields), so it must
        // neither pull this layer into owning the combinator nor be
        // rescanned at every nesting level above it.
        serde_json::Value::Object(object) => {
            object.get("type").and_then(serde_json::Value::as_str) == Some("horizon:climate")
                || object.get("values").is_some_and(contains_climate)
                || object.get("value").is_some_and(contains_climate)
        }
        serde_json::Value::Array(values) => values.iter().any(contains_climate),
        _ => false,
    }
}

/// Canonical tag name for a `has_structure/…` / `has_feature/…` predicate:
/// one resolver for every accepted spelling, so no caller rebuilds (and
/// drifts from) the `minecraft:<family>/<name>` form. Validity of the
/// result is `bound_tag`'s identifier check, as for any other tag. A
/// name already in canonical `<namespace>:<family>/…` form borrows
/// instead of rebuilding the same string per lookup.
fn family_tag<'a>(family: &str, name: &'a str) -> Cow<'a, str> {
    let name = name.strip_prefix('#').unwrap_or(name);
    if let Some((namespace, path)) = name.split_once(':') {
        // A namespaced name keeps its namespace (empty means the
        // default, as identifiers read it): the family segment is
        // inserted after it unless the path already carries it.
        // Prefixing `minecraft:<family>/` instead buried the colon in
        // the path, so `example:village_plains` — the structure id
        // whose tag this is — failed as an invalid identifier rather
        // than resolving `example:has_structure/village_plains`.
        if path
            .strip_prefix(family)
            .is_some_and(|rest| rest.starts_with('/'))
        {
            if namespace.is_empty() {
                Cow::Owned(format!("minecraft:{path}"))
            } else {
                Cow::Borrowed(name)
            }
        } else {
            let namespace = if namespace.is_empty() {
                "minecraft"
            } else {
                namespace
            };
            Cow::Owned(format!("{namespace}:{family}/{path}"))
        }
    } else if let Some(suffix) = name
        .strip_prefix(family)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        Cow::Owned(format!("minecraft:{family}/{suffix}"))
    } else {
        Cow::Owned(format!("minecraft:{family}/{name}"))
    }
}

impl crate::holder_set::HolderLookup for BiomePredicateBindings {
    type Id = BiomeId;
    fn what(&self) -> &str {
        "biome"
    }
    fn entry(&self, id: &str) -> Result<Vec<BiomeId>, String> {
        self.biome(id).map(|b| vec![b]).map_err(|e| e.to_string())
    }
    fn tag(&self, tag: &str) -> Result<Vec<BiomeId>, String> {
        self.bound_tag_ref(tag)
            .map(|set| set.iter().copied().collect())
            .map_err(|e| e.to_string())
    }
    fn all(&self) -> Result<Vec<BiomeId>, String> {
        Ok(self.names.values().copied().collect())
    }
}

#[cfg(test)]
mod ceiling_tests {
    use super::*;
    #[test]
    fn biome_registry_ceiling() {
        let names = (0..8193)
            .map(|i| (format!("test:b{i}"), BiomeId(i)))
            .collect();
        let tags = (0..8193)
            .map(|i| (format!("test:t{i}"), vec!["test:b0".into()]))
            .collect();
        let bindings = BiomePredicateBindings::new(&names, &tags).unwrap();
        assert_eq!(bindings.resolve(r##""#test:t8192""##).unwrap().len(), 1);
        assert_eq!(bindings.resolve(r#""test:b8192""#).unwrap().len(), 1);
    }
    #[test]
    fn a_neoforge_not_set_filters_to_land_biomes() {
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:ocean".into(), BiomeId(1)),
            ("minecraft:desert".into(), BiomeId(2)),
        ]);
        let tags = BTreeMap::from([("minecraft:is_ocean".into(), vec!["minecraft:ocean".into()])]);
        let bindings = BiomePredicateBindings::new(&names, &tags).unwrap();
        let land = bindings
            .resolve(r##"{"type":"neoforge:not","value":"#minecraft:is_ocean"}"##)
            .unwrap();
        assert_eq!(*land, BTreeSet::from([BiomeId(0), BiomeId(2)]));
    }
    #[test]
    fn biome_tag_ceiling() {
        let names = BTreeMap::from([("test:b".into(), BiomeId(0))]);
        let tags = BTreeMap::from([("test:t".into(), vec!["test:b".into(); 8193])]);
        let bindings = BiomePredicateBindings::new(&names, &tags).unwrap();
        assert_eq!(bindings.resolve(r##""#test:t""##).unwrap().len(), 1);
    }
    #[test]
    fn biome_holder_ceiling() {
        let names = BTreeMap::from([("test:b".into(), BiomeId(0))]);
        let bindings = BiomePredicateBindings::new(&names, &BTreeMap::new()).unwrap();
        let json = serde_json::to_string(&vec!["test:b"; 8193]).unwrap();
        assert_eq!(bindings.resolve(&json).unwrap().len(), 1);
    }
    fn climate_settings(
        base_temperature: f32,
        downfall: f32,
    ) -> super::super::biome_temperature::BiomeTemperatureSettings {
        super::super::biome_temperature::BiomeTemperatureSettings {
            base_temperature,
            modifier: super::super::biome_temperature::TemperatureModifier::None,
            has_precipitation: true,
            downfall,
        }
    }
    fn climate_bindings() -> BiomePredicateBindings {
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:desert".into(), BiomeId(1)),
            ("minecraft:snowy_plains".into(), BiomeId(2)),
        ]);
        let tags = BTreeMap::from([
            (
                "minecraft:has_structure/village_plains".into(),
                vec!["minecraft:plains".into()],
            ),
            (
                "minecraft:has_feature/trees_plains".into(),
                vec!["minecraft:plains".into(), "minecraft:snowy_plains".into()],
            ),
            (
                "example:has_structure/village_plains".into(),
                vec!["minecraft:desert".into()],
            ),
        ]);
        BiomePredicateBindings::new(&names, &tags)
            .unwrap()
            .with_climate([
                (BiomeId(0), climate_settings(0.75, 0.25)),
                (BiomeId(1), climate_settings(2.0, 0.0)),
                (BiomeId(2), climate_settings(-0.5, 0.5)),
            ])
            .unwrap()
    }
    #[test]
    fn climate_selector_borders_are_inclusive_and_nest() {
        let bindings = climate_bindings();
        // min == max == the biome's exact temperature selects only it.
        let exact = bindings
            .resolve(r#"{"type":"horizon:climate","temperature":{"min":0.75,"max":0.75}}"#)
            .unwrap();
        assert_eq!(*exact, BTreeSet::from([BiomeId(0)]));
        // `humidity` spells downfall; both ranges must hold.
        let dry_warm = bindings
            .resolve(
                r#"{"type":"horizon:climate","temperature":{"min":0.75},"humidity":{"max":0.25}}"#,
            )
            .unwrap();
        assert_eq!(*dry_warm, BTreeSet::from([BiomeId(0), BiomeId(1)]));
        // Nested in and/or/not like any other biome set.
        let nested = bindings
            .resolve(
                r##"{"type":"neoforge:and","values":[{"type":"horizon:climate","temperature":{"min":0.75}},"#minecraft:has_structure/village_plains"]}"##,
            )
            .unwrap();
        assert_eq!(*nested, BTreeSet::from([BiomeId(0)]));
        let either = bindings
            .resolve(
                r#"{"type":"neoforge:or","values":[{"type":"horizon:climate","temperature":{"max":-0.5}},"minecraft:desert"]}"#,
            )
            .unwrap();
        assert_eq!(*either, BTreeSet::from([BiomeId(1), BiomeId(2)]));
        let negated = bindings
            .resolve(
                r#"{"type":"neoforge:not","value":{"type":"horizon:climate","temperature":{"min":0.75}}}"#,
            )
            .unwrap();
        assert_eq!(*negated, BTreeSet::from([BiomeId(2)]));
    }
    #[test]
    fn climate_exact_decimal_bounds_match_the_float_biome_values() {
        // Plains' vanilla climate (temperature 0.8, downfall 0.4) under
        // Horizon's exact-range selector: the bound values are `f32`,
        // so widening them to `f64` for the comparison put plains
        // above its own `max: 0.8` and selected nothing.
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:desert".into(), BiomeId(1)),
        ]);
        let bindings = BiomePredicateBindings::new(&names, &BTreeMap::new())
            .unwrap()
            .with_climate([
                (BiomeId(0), climate_settings(0.8, 0.4)),
                (BiomeId(1), climate_settings(2.0, 0.0)),
            ])
            .unwrap();
        assert_eq!(
            *bindings
                .resolve(
                    r#"{"type":"horizon:climate","temperature":{"min":0.8,"max":0.8},"downfall":{"min":0.4,"max":0.4}}"#,
                )
                .unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
    }
    #[test]
    fn climate_selector_rejects_malformed_and_unbound() {
        let bindings = climate_bindings();
        for json in [
            r#"{"type":"horizon:climate"}"#,
            r#"{"type":"horizon:climate","temperature":{}}"#,
            r#"{"type":"horizon:climate","temperature":{"min":1.0,"max":0.0}}"#,
            r#"{"type":"horizon:climate","temperature":{"min":"0.75"}}"#,
            r#"{"type":"horizon:climate","temperature":{"min":1e999}}"#,
            r#"{"type":"horizon:climate","downfall":{"max":0.5},"humidity":{"max":0.5}}"#,
            r#"{"type":"horizon:climate","temperature":{"min":0.0},"extra":1}"#,
        ] {
            assert!(bindings.resolve(json).is_err(), "{json}");
        }
        // Unbound climate is an error, never a silently empty set.
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        let unbound = BiomePredicateBindings::new(&names, &BTreeMap::new()).unwrap();
        assert!(
            unbound
                .resolve(r#"{"type":"horizon:climate","temperature":{"min":0.0}}"#)
                .is_err()
        );
        // An empty registry bound with empty climate answers empty.
        let empty = BiomePredicateBindings::new(&BTreeMap::new(), &BTreeMap::new())
            .unwrap()
            .with_climate([])
            .unwrap();
        assert!(
            empty
                .resolve(r#"{"type":"horizon:climate","temperature":{"min":0.0}}"#)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn with_climate_requires_exact_finite_coverage() {
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:desert".into(), BiomeId(1)),
        ]);
        let fresh = || BiomePredicateBindings::new(&names, &BTreeMap::new()).unwrap();
        // Missing one biome.
        assert!(
            fresh()
                .with_climate([(BiomeId(0), climate_settings(0.75, 0.25))])
                .is_err()
        );
        // Unknown biome id.
        assert!(
            fresh()
                .with_climate([
                    (BiomeId(0), climate_settings(0.75, 0.25)),
                    (BiomeId(1), climate_settings(2.0, 0.0)),
                    (BiomeId(99), climate_settings(0.0, 0.0)),
                ])
                .is_err()
        );
        // Repeated biome id.
        assert!(
            fresh()
                .with_climate([
                    (BiomeId(0), climate_settings(0.75, 0.25)),
                    (BiomeId(0), climate_settings(0.75, 0.25)),
                    (BiomeId(1), climate_settings(2.0, 0.0)),
                ])
                .is_err()
        );
        // Non-finite values.
        assert!(
            fresh()
                .with_climate([
                    (BiomeId(0), climate_settings(f32::NAN, 0.25)),
                    (BiomeId(1), climate_settings(2.0, f32::INFINITY)),
                ])
                .is_err()
        );
    }
    #[test]
    fn has_structure_and_feature_spellings_share_one_set() {
        let bindings = climate_bindings();
        let bare = bindings.has_structure_set("village_plains").unwrap();
        for spelling in [
            "has_structure/village_plains",
            "#minecraft:has_structure/village_plains",
            "minecraft:has_structure/village_plains",
        ] {
            assert!(Arc::ptr_eq(
                &bare,
                &bindings.has_structure_set(spelling).unwrap()
            ));
        }
        // A plain `#tag` resolve shares the same bound Arc (output effect:
        // decoration/live callers clone one set, never rebuild it).
        assert!(Arc::ptr_eq(
            &bare,
            &bindings
                .resolve(r##""#minecraft:has_structure/village_plains""##)
                .unwrap()
        ));
        assert_eq!(*bare, BTreeSet::from([BiomeId(0)]));
        assert!(bindings.has_structure("village_plains", BiomeId(0)).unwrap());
        assert!(!bindings.has_structure("village_plains", BiomeId(1)).unwrap());
        // Another namespace's tag is honoured as written.
        assert_eq!(
            *bindings
                .has_structure_set("example:has_structure/village_plains")
                .unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        // A namespaced suffix keeps its namespace with the family
        // segment inserted after it (the structure id form), and an
        // empty namespace is the default one; both share the bound
        // set instead of failing on a colon buried in the path.
        assert!(Arc::ptr_eq(
            &bindings
                .has_structure_set("example:has_structure/village_plains")
                .unwrap(),
            &bindings.has_structure_set("example:village_plains").unwrap()
        ));
        for spelling in [":village_plains", "minecraft:village_plains"] {
            assert!(Arc::ptr_eq(
                &bare,
                &bindings.has_structure_set(spelling).unwrap()
            ));
        }
        assert!(Arc::ptr_eq(
            &bindings.has_feature_set("trees_plains").unwrap(),
            &bindings.has_feature_set(":trees_plains").unwrap()
        ));
        assert_eq!(
            *bindings.has_feature_set("trees_plains").unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(2)])
        );
        assert!(bindings.has_feature("trees_plains", BiomeId(2)).unwrap());
        // Unbound family tags error instead of answering empty.
        assert!(bindings.has_structure_set("no_such_structure").is_err());
        assert!(bindings.has_feature_set("no_such_feature").is_err());
    }
    #[test]
    fn bedrock_bare_names_and_plain_combinators_resolve() {
        // Bedrock data spells biomes/tags bare; both canonicalise to
        // the bound `minecraft:…` identities instead of missing.
        let bindings = climate_bindings();
        assert_eq!(
            *bindings.resolve(r#""plains""#).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        assert_eq!(
            *bindings
                .resolve(r##""#has_structure/village_plains""##)
                .unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        // Plain combinators (no climate beneath) resolve through the
        // shared holder-set owner with the same membership.
        assert_eq!(
            *bindings
                .resolve(
                    r##"{"type":"neoforge:or","values":["desert",{"type":"neoforge:not","value":"#minecraft:has_feature/trees_plains"}]}"##
                )
                .unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        // A climate selector inside an id list is still refused:
        // lists hold ids only, climate nests via combinators alone.
        assert!(
            bindings
                .resolve(r#"[{"type":"horizon:climate","temperature":{"min":0.0}}]"#)
                .is_err()
        );
    }
    #[test]
    fn holder_set_borders_resolve_through_bindings() {
        let bindings = climate_bindings();
        assert_eq!(
            *bindings.resolve(r#"{"type":"neoforge:any"}"#).unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(1), BiomeId(2)])
        );
        for json in [
            r#"{"type":"neoforge:and","values":[]}"#,
            r#"{"type":"neoforge:or","values":[]}"#,
        ] {
            assert!(bindings.resolve(json).unwrap().is_empty(), "{json}");
        }
        assert!(bindings.resolve(r#""minecraft:unknown""#).is_err());
        assert!(bindings.resolve(r##""#minecraft:unknown""##).is_err());
        assert!(bindings.resolve(r#"{"type":"neoforge:and"}"#).is_err());
        assert!(bindings.resolve(r#"{"type":"neoforge:not"}"#).is_err());
    }
    #[test]
    fn climate_beneath_a_combinator_keeps_shared_decoder_rules() {
        let bindings = climate_bindings();
        let climate = r#"{"type":"horizon:climate","temperature":{"min":0.75}}"#;
        // Bare combinator ids are `minecraft:and`/`or`/`not`, not
        // NeoForge's: a climate selector beneath one does not make
        // it resolve where the same shape without climate errors.
        for json in [
            format!(r#"{{"type":"and","values":[{climate}]}}"#),
            format!(r#"{{"type":"or","values":[{climate}]}}"#),
            format!(r#"{{"type":"not","value":{climate}}}"#),
            // A stray field from another combinator is refused, not
            // silently dropped, even with climate in the real field.
            format!(
                r#"{{"type":"neoforge:or","values":[{climate}],"value":"minecraft:desert"}}"#
            ),
            format!(
                r#"{{"type":"neoforge:and","values":[{climate}],"value":"minecraft:desert"}}"#
            ),
            format!(
                r#"{{"type":"neoforge:not","value":{climate},"values":["minecraft:desert"]}}"#
            ),
        ] {
            assert!(bindings.resolve(&json).is_err(), "{json}");
        }
        // A climate selector in an unrelated extra field is not a
        // nested holder set: the combinator resolves by its real
        // members alone, exactly as the shared decoder reads it.
        assert_eq!(
            *bindings
                .resolve(&format!(
                    r#"{{"type":"neoforge:or","values":["minecraft:desert"],"extra":{climate}}}"#
                ))
                .unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        // The well-formed climate combinators still resolve.
        assert_eq!(
            *bindings
                .resolve(&format!(r#"{{"type":"neoforge:or","values":[{climate}]}}"#))
                .unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(1)])
        );
    }
    #[test]
    fn canonical_lookups_share_the_bound_set_and_invalid_still_refuse() {
        // Regression for the exact-canonical fast paths (`new` tag
        // entries, `bound_tag`, `biome`, borrowed `family_tag`): the
        // canonical spelling data files carry must share the one
        // bound Arc, while bare spellings still canonicalise and
        // invalid/unknown spellings still refuse instead of hitting
        // or missing silently.
        let bindings = climate_bindings();
        let bare = bindings.has_structure_set("village_plains").unwrap();
        for spelling in [
            "minecraft:has_structure/village_plains",
            "#minecraft:has_structure/village_plains",
        ] {
            assert!(Arc::ptr_eq(
                &bare,
                &bindings.has_structure_set(spelling).unwrap()
            ));
        }
        let foreign = bindings
            .has_structure_set("example:has_structure/village_plains")
            .unwrap();
        assert!(Arc::ptr_eq(
            &foreign,
            &bindings
                .has_structure_set("#example:has_structure/village_plains")
                .unwrap()
        ));
        assert_eq!(
            *bindings.resolve(r#""minecraft:plains""#).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        assert_eq!(
            *bindings.resolve(r#""plains""#).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        for json in [r#""Minecraft:Plains""#, r#""..:plains""#, r#""""#, r##""#""##] {
            assert!(bindings.resolve(json).is_err(), "{json}");
        }
        assert!(bindings
            .has_structure_set("Minecraft:has_structure/village_plains")
            .is_err());
        assert!(bindings
            .has_structure_set("minecraft:has_structure/unknown")
            .is_err());
        // Tag entries at bind time: canonical and bare spellings of
        // one biome dedupe to the same member; invalid and unknown
        // entries still refuse the whole binding.
        let names = BTreeMap::from([("minecraft:plains".into(), BiomeId(0))]);
        let mixed = BiomePredicateBindings::new(
            &names,
            &BTreeMap::from([(
                "minecraft:is_plains".into(),
                vec!["minecraft:plains".into(), "plains".into()],
            )]),
        )
        .unwrap();
        assert_eq!(
            *mixed.resolve(r##""#minecraft:is_plains""##).unwrap(),
            BTreeSet::from([BiomeId(0)])
        );
        for entry in ["..:plains", "minecraft:unknown"] {
            assert!(BiomePredicateBindings::new(
                &names,
                &BTreeMap::from([("minecraft:is_plains".into(), vec![entry.into()])]),
            )
            .is_err());
        }
    }
    #[test]
    fn climate_scan_once_deep_nest_and_plain_subtrees_keep_shared_rules() {
        // Regression for threading the entry `contains_climate` scan
        // down instead of rescanning every combinator's subtree: a
        // deep climate nest and plain combinators beneath a
        // climate-bearing ancestor resolve to the same membership as
        // the per-level scan did, and malformed plain shapes beneath
        // one still refuse through the shared decoder's guards.
        let bindings = climate_bindings();
        let climate = r#"{"type":"horizon:climate","temperature":{"min":0.75}}"#;
        // 64 negations (even) around the selector: its own set.
        let mut deep = climate.to_string();
        for _ in 0..64 {
            deep = format!(r#"{{"type":"neoforge:not","value":{deep}}}"#);
        }
        assert_eq!(
            *bindings.resolve(&deep).unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(1)])
        );
        // Plain and/or/not nested under a climate-bearing `or`:
        // not(trees_plains) = {desert}, and with {desert, plains}
        // stays {desert}, or with the cold selector adds snowy.
        assert_eq!(
            *bindings
                .resolve(
                    r##"{"type":"neoforge:or","values":[{"type":"horizon:climate","temperature":{"max":-0.5}},{"type":"neoforge:and","values":[{"type":"neoforge:not","value":"#minecraft:has_feature/trees_plains"},{"type":"neoforge:or","values":["minecraft:desert","minecraft:plains"]}]}]}"##
                )
                .unwrap(),
            BTreeSet::from([BiomeId(1), BiomeId(2)])
        );
        // Malformed plain combinators beneath the climate ancestor
        // still error instead of folding here: stray fields, a
        // non-list `values`, and a bare (non-NeoForge) combinator id.
        for json in [
            format!(
                r#"{{"type":"neoforge:or","values":[{climate},{{"type":"neoforge:or","values":["minecraft:desert"],"value":"minecraft:plains"}}]}}"#
            ),
            format!(
                r#"{{"type":"neoforge:or","values":[{climate},{{"type":"neoforge:not","value":"minecraft:desert","values":["minecraft:plains"]}}]}}"#
            ),
            format!(
                r#"{{"type":"neoforge:or","values":[{climate},{{"type":"neoforge:and","values":"minecraft:desert"}}]}}"#
            ),
            format!(
                r#"{{"type":"neoforge:or","values":[{climate},{{"type":"and","values":["minecraft:desert"]}}]}}"#
            ),
        ] {
            assert!(bindings.resolve(&json).is_err(), "{json}");
        }
    }
    #[test]
    fn smaller_side_folding_and_borrowed_contains_keep_membership_and_errors() {
        // Regression for iterating the smaller side of an and/or
        // fold, casting climate bounds to `f32` once, and answering
        // family membership from the borrowed bound set: membership
        // is unchanged in both size orders, a later member's error
        // still propagates once the fold is empty/full, and bounds
        // past the `f32` range saturate as the per-biome cast did.
        let bindings = climate_bindings();
        let all = r#"{"type":"horizon:climate","temperature":{"min":-0.5}}"#;
        // Intersection walking the smaller (second) set, and the
        // larger-second order through `retain`.
        assert_eq!(
            *bindings
                .resolve(&format!(
                    r#"{{"type":"neoforge:and","values":[{all},"minecraft:desert"]}}"#
                ))
                .unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        assert_eq!(
            *bindings
                .resolve(&format!(
                    r#"{{"type":"neoforge:and","values":["minecraft:desert",{all}]}}"#
                ))
                .unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        // Union inserting the smaller set into the larger (second
        // member larger, so the fold swaps sides first).
        assert_eq!(
            *bindings
                .resolve(&format!(
                    r#"{{"type":"neoforge:or","values":["minecraft:desert",{all}]}}"#
                ))
                .unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(1), BiomeId(2)])
        );
        // No short-circuit: unknown members after an empty `and` /
        // a full `or` still refuse instead of being skipped.
        for json in [
            format!(
                r#"{{"type":"neoforge:and","values":[{{"type":"horizon:climate","temperature":{{"min":99.0}}}},"minecraft:unknown"]}}"#
            ),
            format!(
                r#"{{"type":"neoforge:or","values":[{all},"minecraft:unknown"]}}"#
            ),
        ] {
            assert!(bindings.resolve(&json).is_err(), "{json}");
        }
        // Bounds beyond `f32` saturate to infinities under the cast:
        // a huge max/min pair still brackets every biome, a huge
        // min alone brackets none.
        assert_eq!(
            *bindings
                .resolve(
                    r#"{"type":"horizon:climate","temperature":{"min":-1e40,"max":1e40}}"#,
                )
                .unwrap(),
            BTreeSet::from([BiomeId(0), BiomeId(1), BiomeId(2)])
        );
        assert!(
            bindings
                .resolve(r#"{"type":"horizon:climate","temperature":{"min":1e40}}"#)
                .unwrap()
                .is_empty()
        );
        // Borrowed membership: every spelling answers the same, and
        // unknown family tags still error for both families.
        for spelling in [
            "village_plains",
            "has_structure/village_plains",
            "#minecraft:has_structure/village_plains",
            ":village_plains",
        ] {
            assert!(bindings.has_structure(spelling, BiomeId(0)).unwrap());
            assert!(!bindings.has_structure(spelling, BiomeId(1)).unwrap());
        }
        assert!(bindings.has_feature("trees_plains", BiomeId(2)).unwrap());
        assert!(!bindings.has_feature("trees_plains", BiomeId(1)).unwrap());
        assert!(bindings.has_structure("no_such_structure", BiomeId(0)).is_err());
        assert!(bindings.has_feature("no_such_feature", BiomeId(0)).is_err());
    }
    #[test]
    fn family_suffix_index_shares_sets_and_misses_keep_canonical_errors() {
        // Regression for the suffix index answering bare and
        // default-namespace family lookups without allocating the
        // canonical tag string: every such spelling shares the one
        // bound Arc, the two families stay separate under one
        // suffix, a nested suffix resolves, a plain tag of the same
        // suffix is not a family set, and unknown/invalid spellings
        // still refuse through the canonical fallback.
        let names = BTreeMap::from([
            ("minecraft:plains".into(), BiomeId(0)),
            ("minecraft:desert".into(), BiomeId(1)),
            ("minecraft:snowy_plains".into(), BiomeId(2)),
        ]);
        let tags = BTreeMap::from([
            (
                "minecraft:has_structure/village_plains".into(),
                vec!["minecraft:plains".into()],
            ),
            (
                "minecraft:has_feature/village_plains".into(),
                vec!["minecraft:desert".into()],
            ),
            (
                "minecraft:has_structure/nested/village".into(),
                vec!["minecraft:snowy_plains".into()],
            ),
            (
                "minecraft:only_a_plain_tag".into(),
                vec!["minecraft:plains".into()],
            ),
            (
                "example:has_structure/village_plains".into(),
                vec!["minecraft:desert".into()],
            ),
        ]);
        let bindings = BiomePredicateBindings::new(&names, &tags).unwrap();
        let structure = bindings.has_structure_set("village_plains").unwrap();
        for spelling in [
            "has_structure/village_plains",
            ":village_plains",
            ":has_structure/village_plains",
            "minecraft:village_plains",
            "minecraft:has_structure/village_plains",
            "#village_plains",
            "#minecraft:village_plains",
            "#minecraft:has_structure/village_plains",
        ] {
            assert!(
                Arc::ptr_eq(&structure, &bindings.has_structure_set(spelling).unwrap()),
                "{spelling}"
            );
            assert!(bindings.has_structure(spelling, BiomeId(0)).unwrap());
            assert!(!bindings.has_structure(spelling, BiomeId(1)).unwrap());
        }
        // Same suffix, other family: its own set, never the index
        // slot of the first family.
        let feature = bindings.has_feature_set("village_plains").unwrap();
        assert_eq!(*feature, BTreeSet::from([BiomeId(1)]));
        assert!(!Arc::ptr_eq(&structure, &feature));
        // A nested suffix is one index key, in bare and prefixed
        // spellings alike.
        assert_eq!(
            *bindings.has_structure_set("nested/village").unwrap(),
            BTreeSet::from([BiomeId(2)])
        );
        assert!(Arc::ptr_eq(
            &bindings.has_structure_set("nested/village").unwrap(),
            &bindings
                .has_structure_set("has_structure/nested/village")
                .unwrap()
        ));
        // Another namespace still resolves through the canonical
        // path to its own tag, not the minecraft index entry.
        assert_eq!(
            *bindings.has_structure_set("example:village_plains").unwrap(),
            BTreeSet::from([BiomeId(1)])
        );
        // A plain tag sharing the suffix does not become a family
        // set, and unknown/invalid spellings still error.
        assert!(bindings.has_structure_set("only_a_plain_tag").is_err());
        assert!(bindings.has_feature_set("only_a_plain_tag").is_err());
        for spelling in [
            "no_such_structure",
            "Village_Plains",
            "minecraft:Village_Plains",
            "..:village_plains",
            "example:no_such_structure",
        ] {
            assert!(bindings.has_structure_set(spelling).is_err(), "{spelling}");
            assert!(
                bindings.has_structure(spelling, BiomeId(0)).is_err(),
                "{spelling}"
            );
        }
    }
}

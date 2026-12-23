//! The eight terrain-router fields used by Java Edition 26.3.
use super::{DecodeError, climate::ClimateSampler, density::DensityRegistry};
use horizon_core::density::{
    DensitySampler,
    graph::{CompileError, DensityCompiler, FunctionId},
};
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::{borrow::Cow, fmt, sync::Arc};

/// Declaration and compilation order: the six climate fields, surface, density.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum RouterField {
    Temperature,
    Vegetation,
    Continents,
    Erosion,
    Depth,
    Ridges,
    ChunkSurfaceLevel,
    FinalDensity,
}
impl RouterField {
    pub const ALL: [Self; 8] = [
        Self::Temperature,
        Self::Vegetation,
        Self::Continents,
        Self::Erosion,
        Self::Depth,
        Self::Ridges,
        Self::ChunkSurfaceLevel,
        Self::FinalDensity,
    ];
    pub const fn name(self) -> &'static str {
        match self {
            Self::Temperature => "temperature",
            Self::Vegetation => "vegetation",
            Self::Continents => "continents",
            Self::Erosion => "erosion",
            Self::Depth => "depth",
            Self::Ridges => "ridges",
            Self::ChunkSurfaceLevel => "chunk_surface_level",
            Self::FinalDensity => "final_density",
        }
    }
}

/// Root IDs belong to the registry graph used to decode this router.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NoiseRouter {
    functions: [FunctionId; 8],
}
impl NoiseRouter {
    /// Decode the router object itself. Noise settings, aquifer and material
    /// configuration are separate codecs and are not parsed by this method.
    /// Missing/null fields or any invalid root leave the registry unchanged.
    /// One leading UTF-8 BOM (a Windows/Android-authored pack file) is
    /// stripped, as the density decoder already does for each root; a
    /// second BOM is still invalid JSON and is rejected.
    pub fn from_json(json: &str, registry: &mut DensityRegistry) -> Result<Self, DecodeError> {
        // Only the eight known roots are borrowed out of the document;
        // unknown fields are scanned and dropped, never copied. Decoding
        // into the shared `Object` map instead allocated a tree node, a
        // key string and a boxed copy of every value — each inline
        // density tree in full, plus however large an unknown field a
        // pack carries — only to hand the copies back as `&str` slices.
        let fields: Fields<'_> =
            serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        // Stack array: the field count is fixed, so no heap allocation.
        // An explicit `null` is a present value the codec rejects under
        // the field's own name, the same refusal `required` gave it; the
        // first missing/null field in declaration order names the error.
        let inputs: [&str; 8] = try_array(|i| {
            fields.roots[i]
                .filter(|raw| raw.get() != "null")
                .map(|raw| raw.get())
                .ok_or(DecodeError::Field(RouterField::ALL[i].name()))
        })?;
        // A root repeated byte-for-byte from an earlier field — several
        // fields bound to one shared reference or constant, as
        // flat/custom routers do, or the same inline tree pasted per
        // field — is decoded once, not once per binding: each repeat
        // otherwise re-scans and re-walks the whole tree in the loader
        // (and re-boxes its raw text) only for graph insertion to
        // deduplicate it back to the ID the first binding already got.
        // Unique roots keep first-occurrence order and still go through
        // the one atomic `decode_functions` call, so a failure leaves
        // the registry unchanged and every root — duplicate or not —
        // receives the ID the per-binding decode assigned it: a repeat
        // inserted no new graph nodes, so dropping it cannot shift the
        // IDs of the roots decoded after it. Roots that merely mean
        // the same tree with different whitespace are not merged here;
        // the loader still deduplicates those. The only cost when all
        // eight roots differ is comparing each against the earlier
        // ones (at most 28 comparisons, against decoding eight
        // trees). Length decides most of those comparisons on its
        // own — roots of different lengths cannot be byte-identical,
        // so they are separated without touching their bytes at all.
        // Only a same-length pair of large roots needs more: a plain
        // string comparison of two large inline trees of equal
        // length scans until their first differing byte, so eight
        // same-shaped kilobyte trees differing only in a late
        // constant paid up to 28 near-full scans before decoding
        // even started. Such a pair therefore gets an O(1) sampled
        // fingerprint first (see `root_fingerprint`): equal roots
        // always share it, so a differing fingerprint proves the
        // roots differ without touching the bytes between the
        // samples, and only a fingerprint match falls through to
        // the exact comparison that alone decides a merge.
        // Fingerprints are computed lazily, on the first
        // same-length comparison that needs one, and memoized per
        // unique root: a router whose roots all differ in length
        // never pays for a single sampled window.
        //
        // The fingerprint gate is 256 bytes, not the 32 the sampler
        // itself supports: below that, the fingerprint's fixed
        // cost (three sampled windows plus the memoized slots
        // below) exceeds a direct comparison, which the platform
        // memcmp finishes in a few vector steps even when the
        // roots differ only in their last byte. Measured on a
        // standalone copy of this scan (interleaved best-of
        // chunks): eight distinct 98-byte gradient trees scanned
        // in 8.36ms with a 32-byte gate against 2.85ms at 256, and
        // eight copies of one such tree in 2.90ms against 0.95ms,
        // while eight distinct 4KB trees stayed at 8.48ms/8.32ms
        // (the fingerprint still caps those scans; without it
        // they took 100.68ms). Roots under the gate — references,
        // constants and small inline trees — therefore compare
        // directly, and only roots large enough for a scan to
        // hurt pay for sampling.
        let mut unique: [&str; 8] = [""; 8];
        // Memoized fingerprints of the unique roots, filled lazily
        // by the scan below; `None` means "not needed yet". The
        // scan only consults a slot for a root of 256+ bytes, whose
        // fingerprint is always present, so a filled slot is never
        // recomputed.
        let mut unique_fingerprints: [Option<[u64; 3]>; 8] = [None; 8];
        let mut unique_len = 0;
        let mut binding = [0usize; 8];
        for (index, &input) in inputs.iter().enumerate() {
            // This root's fingerprint, computed at most once and
            // only if a same-length large root precedes it.
            let mut input_fingerprint: Option<[u64; 3]> = None;
            let mut found = None;
            for position in 0..unique_len {
                let root = unique[position];
                if root.len() != input.len() {
                    continue;
                }
                if input.len() >= 256 {
                    let candidate = *input_fingerprint.get_or_insert_with(|| {
                        root_fingerprint(input).expect("256+ byte root has a fingerprint")
                    });
                    let existing = *unique_fingerprints[position].get_or_insert_with(|| {
                        root_fingerprint(root).expect("256+ byte root has a fingerprint")
                    });
                    if candidate != existing {
                        continue;
                    }
                }
                if root == input {
                    found = Some(position);
                    break;
                }
            }
            binding[index] = match found {
                Some(position) => position,
                None => {
                    unique[unique_len] = input;
                    // Keep any fingerprint this root already paid
                    // for, so later same-length roots reuse it
                    // instead of sampling this root again.
                    unique_fingerprints[unique_len] = input_fingerprint;
                    unique_len += 1;
                    unique_len - 1
                }
            };
        }
        let decoded = registry.decode_functions(&unique[..unique_len])?;
        let functions: [FunctionId; 8] = try_array(|i| {
            decoded
                .get(binding[i])
                .copied()
                .ok_or(DecodeError::Field("router field count"))
        })?;
        Ok(Self { functions })
    }
    // Cross-crate accessor on the chunk-setup path: without `#[inline]`
    // (and absent LTO) every call pays a real function call for one
    // array index. `name` above needs no hint — it is already `const`.
    #[inline]
    pub fn function(self, field: RouterField) -> FunctionId {
        self.functions[field as usize]
    }
    /// One compiler owns the cache namespace for every router field. Existing
    /// compiler samplers and cache IDs are reused rather than reset per root.
    pub fn compile(self, compiler: &mut DensityCompiler) -> Result<RouterSamplers, CompileError> {
        Ok(RouterSamplers {
            samplers: self.compile_first(compiler)?,
        })
    }
    /// Compile only the six climate roots, in vanilla's sampler-binding order.
    pub fn compile_climate(
        self,
        compiler: &mut DensityCompiler,
    ) -> Result<ClimateSampler, CompileError> {
        Ok(ClimateSampler::new(self.compile_first(compiler)?))
    }
    /// Compile the first `N` roots in declaration order (`N` is 8 for
    /// the full router, 6 for climate; both call sites fix it by type).
    ///
    /// A root repeated from an earlier field — several fields bound to
    /// one shared reference or constant, as flat/custom routers do,
    /// and identical inline trees, which graph insertion deduplicates
    /// to one ID — reuses the sampler already built for that ID
    /// instead of asking the compiler again: `get_sampler` would hash
    /// the ID, probe its sampler map and clone the very `Arc` already
    /// held here. Comparing the ID against the earlier roots (at most
    /// 28 integer comparisons for eight fields, the only cost added
    /// when every root is distinct) and cloning the held `Arc` keeps
    /// sampler identity and the shared cache namespace exactly as the
    /// compiler-cache hit did, and a duplicate cannot newly fail: its
    /// first occurrence in this call already compiled, so the repeat
    /// lookup could only have been a cache hit. The first error still
    /// stops the compile in declaration order.
    fn compile_first<const N: usize>(
        self,
        compiler: &mut DensityCompiler,
    ) -> Result<[Arc<dyn DensitySampler>; N], CompileError> {
        debug_assert!(N <= self.functions.len());
        let mut slots: [Option<Arc<dyn DensitySampler>>; N] = std::array::from_fn(|_| None);
        for index in 0..N {
            let sampler =
                match (0..index).find(|&prev| self.functions[prev] == self.functions[index]) {
                    Some(prev) => slots[prev]
                        .as_ref()
                        .expect("earlier slot filled above")
                        .clone(),
                    None => compiler.get_sampler(self.functions[index])?,
                };
            slots[index] = Some(sampler);
        }
        Ok(slots.map(|slot| slot.expect("every slot filled above")))
    }
}
/// The eight codec roots, borrowed from the document being decoded, in
/// [`RouterField::ALL`] order.
struct Fields<'a> {
    roots: [Option<&'a RawValue>; 8],
}

impl<'de> serde::Deserialize<'de> for Fields<'de> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct FieldsVisitor;

        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = Fields<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("noise router object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut fields = Fields { roots: [None; 8] };
                // Keys borrow unless escaped (`temper\u0061ture` still
                // names `temperature`, as it did through the map decoder
                // and as Gson reads it). A repeated field keeps its last
                // value, again as the map decoder and Gson do; a derived
                // struct would refuse the duplicate instead.
                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    // Direct dispatch instead of scanning `ALL` and
                    // re-matching `name()` for every candidate: an
                    // unknown key (a newer root this build drops, say)
                    // used to pay all eight name comparisons before
                    // being ignored, and `final_density` paid eight to
                    // be found. The match decides on length and bytes
                    // once; the index still comes from the enum, so
                    // declaration order stays single-owned by
                    // `RouterField` itself. Arms are exact names only —
                    // a near miss (`temperatures`, `Temperature`) is an
                    // unknown field, never a binding.
                    let field = match key.as_ref() {
                        "temperature" => Some(RouterField::Temperature),
                        "vegetation" => Some(RouterField::Vegetation),
                        "continents" => Some(RouterField::Continents),
                        "erosion" => Some(RouterField::Erosion),
                        "depth" => Some(RouterField::Depth),
                        "ridges" => Some(RouterField::Ridges),
                        "chunk_surface_level" => Some(RouterField::ChunkSurfaceLevel),
                        "final_density" => Some(RouterField::FinalDensity),
                        _ => None,
                    };
                    match field {
                        Some(field) => fields.roots[field as usize] = Some(map.next_value()?),
                        None => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(fields)
            }
        }

        deserializer.deserialize_map(FieldsVisitor)
    }
}

#[derive(Clone, Debug)]
pub struct RouterSamplers {
    samplers: [Arc<dyn DensitySampler>; 8],
}
impl RouterSamplers {
    // Same cross-crate accessor reasoning as `NoiseRouter::function`:
    // one array index, called while binding samplers for a chunk.
    // Returning the held `Arc` by reference (never a rebuilt sampler)
    // is what keeps every field on the shared cache namespace.
    #[inline]
    pub fn get(&self, field: RouterField) -> &Arc<dyn DensitySampler> {
        &self.samplers[field as usize]
    }
    // Same cross-crate accessor reasoning as `get` above: this was the
    // one binding accessor left without the hint, so a caller in
    // another crate paid a real call (absent LTO) around six `Arc`
    // clones and the `ClimateSampler` construction. Inlining changes
    // no identity: the clones are still of the held samplers, in
    // declaration order, so the shared cache namespace is untouched.
    #[inline]
    pub fn climate_sampler(&self) -> ClimateSampler {
        ClimateSampler::new(std::array::from_fn(|i| self.samplers[i].clone()))
    }
}

/// Sampled fingerprint of one router root: the first, middle and
/// last eight bytes, or `None` for a root under 32 bytes (too
/// short for three disjoint windows). This is only a pre-filter
/// for the duplicate scan in [`NoiseRouter::from_json`], never an
/// equality proof: the scan asks for a fingerprint only from
/// same-length roots of 256+ bytes — below that a direct
/// comparison is cheaper than sampling — where the result is
/// always `Some`, and identical roots
/// sample identical windows (same length, same offsets), so
/// differing fingerprints prove the roots differ, while matching
/// fingerprints still go through the exact byte comparison. A
/// root differing only between the sampled windows therefore
/// costs the same scan as before, never a wrong merge.
fn root_fingerprint(root: &str) -> Option<[u64; 3]> {
    let bytes = root.as_bytes();
    if bytes.len() < 32 {
        return None;
    }
    let window = |start: usize| {
        u64::from_le_bytes(
            bytes[start..start + 8]
                .try_into()
                .expect("sampled window inside root"),
        )
    };
    Some([window(0), window(bytes.len() / 2 - 4), window(bytes.len() - 8)])
}

/// Fallible `array::from_fn`: fills a fixed-size stack array in index
/// order, stopping at the first error, without a heap allocation.
/// (`Iterator::collect` cannot build an array directly.)
fn try_array<T, E, const N: usize>(
    mut build: impl FnMut(usize) -> Result<T, E>,
) -> Result<[T; N], E> {
    let mut slots: [Option<T>; N] = std::array::from_fn(|_| None);
    for (index, slot) in slots.iter_mut().enumerate() {
        *slot = Some(build(index)?);
    }
    Ok(slots.map(|slot| slot.expect("every slot filled above")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::density::SamplerContext;
    use std::collections::BTreeMap;

    #[test]
    fn roots_share_holder_cache_and_failed_router_leaves_graph_unchanged() {
        let mut registry = DensityRegistry::from_json(
            &BTreeMap::new(),
            &BTreeMap::from([(
                "minecraft:shared".into(),
                r#"{"type":"cache","input":{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":1}}"#.into(),
            )]),
        )
        .unwrap();
        let object: BTreeMap<_, _> = RouterField::ALL
            .iter()
            .map(|field| (field.name(), "minecraft:shared"))
            .collect();
        let json = serde_json::to_string(&object).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(123.0))
            .unwrap();
        let invalid = json
            .replace(
                "\"temperature\":\"minecraft:shared\"",
                "\"temperature\":123",
            )
            .replace(
                "\"final_density\":\"minecraft:shared\"",
                "\"final_density\":{\"type\":\"missing\"}",
            );
        assert!(NoiseRouter::from_json(&invalid, &mut registry).is_err());
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
        let router = NoiseRouter::from_json(&json, &mut registry).unwrap();
        for field in RouterField::ALL {
            assert_eq!(
                router.function(field),
                registry.reference("minecraft:shared").unwrap()
            );
        }
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        assert_eq!(compiler.cache_count(), 1);
        let mut context = SamplerContext::cached();
        for field in RouterField::ALL {
            assert_eq!(
                samplers
                    .get(field)
                    .sample_value(&mut context, [4, 99, -32])
                    .unwrap(),
                -0.5
            );
        }
    }

    /// Distinct constant per field, keys deliberately scrambled: binding is
    /// by field name, and no field permutation can pass unnoticed (the
    /// shared-root test above cannot see a swap). Values are the 1-based
    /// declaration index, so climate parameters are index * 10000 in
    /// temperature..ridges order.
    const DISTINCT_JSON: &str = r#"{"final_density":8,"ridges":6,"depth":5,
        "chunk_surface_level":7,"erosion":4,"continents":3,"vegetation":2,
        "temperature":1}"#;

    #[test]
    fn distinct_fields_bind_by_name_and_climate_axes_stay_in_order() {
        assert_eq!(
            RouterField::ALL.map(RouterField::name),
            [
                "temperature",
                "vegetation",
                "continents",
                "erosion",
                "depth",
                "ridges",
                "chunk_surface_level",
                "final_density",
            ]
        );
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(DISTINCT_JSON, &mut registry).unwrap();
        // Every field is its own root, none aliased to another field.
        for (i, field) in RouterField::ALL.iter().enumerate() {
            for other in &RouterField::ALL[i + 1..] {
                assert_ne!(router.function(*field), router.function(*other));
            }
        }
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (i, field) in RouterField::ALL.iter().enumerate() {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [0, 0, 0])
                    .unwrap(),
                (i + 1) as f32,
                "{}",
                field.name()
            );
        }
        // Both climate routes expose exactly the first six fields, in
        // declaration order, quantized x10000 with the zero offset last.
        let expected = [10_000, 20_000, 30_000, 40_000, 50_000, 60_000, 0];
        assert_eq!(
            samplers
                .climate_sampler()
                .sample(&mut context, [0, 0, 0])
                .unwrap()
                .parameters(),
            expected
        );
        assert_eq!(
            router
                .compile_climate(&mut compiler)
                .unwrap()
                .sample(&mut context, [0, 0, 0])
                .unwrap()
                .parameters(),
            expected
        );
    }

    #[test]
    fn missing_or_null_field_is_rejected_and_leaves_registry_unchanged() {
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(123.0))
            .unwrap();
        let full: serde_json::Value = serde_json::from_str(DISTINCT_JSON).unwrap();
        for field in RouterField::ALL {
            for broken in [
                {
                    let mut object = full.clone();
                    object.as_object_mut().unwrap().remove(field.name());
                    object
                },
                {
                    let mut object = full.clone();
                    object[field.name()] = serde_json::Value::Null;
                    object
                },
            ] {
                assert!(
                    NoiseRouter::from_json(&broken.to_string(), &mut registry).is_err(),
                    "{}",
                    field.name()
                );
            }
        }
        // No failed decode inserted anything: the next node still gets the
        // ID it would have had before all sixteen failures.
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
    }

    #[test]
    fn recompiling_reuses_the_same_sampler_arcs_and_cache_namespace() {
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(DISTINCT_JSON, &mut registry).unwrap();
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let first = router.compile(&mut compiler).unwrap();
        let caches = compiler.cache_count();
        // A second full compile and a climate-only compile must hand back
        // the compiler's existing samplers, not rebuild or re-cache them:
        // rebuilding would split the shared cache namespace per root.
        let second = router.compile(&mut compiler).unwrap();
        for field in RouterField::ALL {
            assert!(
                Arc::ptr_eq(first.get(field), second.get(field)),
                "{}",
                field.name()
            );
        }
        router.compile_climate(&mut compiler).unwrap();
        assert_eq!(compiler.cache_count(), caches);
    }

    #[test]
    fn one_leading_bom_is_stripped_and_a_second_is_rejected_atomically() {
        // A BOM-prefixed pack file decodes and binds exactly like the
        // plain form; before the strip, serde_json rejected it outright
        // even though each root alone would have been accepted.
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router =
            NoiseRouter::from_json(&format!("\u{feff}{DISTINCT_JSON}"), &mut registry).unwrap();
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (i, field) in RouterField::ALL.iter().enumerate() {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [0, 0, 0])
                    .unwrap(),
                (i + 1) as f32,
                "{}",
                field.name()
            );
        }
        // Only one BOM is stripped: a doubled BOM stays invalid and the
        // failed decode inserts nothing into the registry.
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(123.0))
            .unwrap();
        assert!(
            NoiseRouter::from_json(&format!("\u{feff}\u{feff}{DISTINCT_JSON}"), &mut registry)
                .is_err()
        );
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
    }

    #[test]
    fn borrowed_decode_keeps_map_decoder_semantics() {
        // Regression guard for the borrowed-field decoder: everything
        // the old `Object` map accepted or refused must keep its
        // outcome, only without copying the document. One document
        // carries all three acceptances at once — an unknown nested
        // field (whose out-of-range number is scanned, not evaluated),
        // a repeated field keeping its last value, and an escaped key
        // still naming its field — and must bind 1..=8 exactly as
        // DISTINCT_JSON does.
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(
            r#"{"temperature":99,"extra":{"a":[1e9999,{"b":"c"}]},
                "vegetation":null,"vegetation":2,"continents":3,
                "erosion":4,"depth":5,"ridges":6,"chunk_surface_level":7,
                "final_density":8,"temper\u0061ture":1}"#,
            &mut registry,
        )
        .unwrap();
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (i, field) in RouterField::ALL.iter().enumerate() {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [0, 0, 0])
                    .unwrap(),
                (i + 1) as f32,
                "{}",
                field.name()
            );
        }
        // The refusals keep their names and stay atomic: a trailing
        // duplicate `null` overwrites the good value and is refused
        // under its own field, the first missing field in declaration
        // order names itself even when a later field is present, and a
        // non-object document is a JSON error, not a field error.
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(123.0))
            .unwrap();
        assert!(matches!(
            NoiseRouter::from_json(
                &format!("{},\"temperature\":null}}", &DISTINCT_JSON[..DISTINCT_JSON.len() - 1]),
                &mut registry,
            ),
            Err(DecodeError::Field("temperature"))
        ));
        assert!(matches!(
            NoiseRouter::from_json(r#"{"final_density":8}"#, &mut registry),
            Err(DecodeError::Field("temperature"))
        ));
        assert!(matches!(
            NoiseRouter::from_json("[1,2,3,4,5,6,7,8]", &mut registry),
            Err(DecodeError::Json(_))
        ));
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
    }

    #[test]
    fn key_dispatch_binds_exact_names_only_and_near_misses_stay_unknown() {
        // Regression guard for the direct key dispatch: every arm must
        // be the exact field name, so renaming one field in the
        // document to a near miss — plural, wrong case, or the name
        // minus its last letter — leaves that field
        // missing and named by the error, instead of binding through
        // a prefix/case-insensitive arm. All other fields stay
        // present, so the named field is the renamed one in every
        // case (it is the only missing field, whatever its position).
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(123.0))
            .unwrap();
        for field in RouterField::ALL {
            for near_miss in [
                format!("{}s", field.name()),
                field.name().to_uppercase(),
                // The name minus its last letter: a strict prefix,
                // never a binding.
                field.name()[..field.name().len() - 1].to_owned(),
            ] {
                let json = DISTINCT_JSON.replace(
                    &format!("\"{}\"", field.name()),
                    &format!("\"{near_miss}\""),
                );
                assert!(
                    matches!(
                        NoiseRouter::from_json(&json, &mut registry),
                        Err(DecodeError::Field(name)) if name == field.name()
                    ),
                    "{} renamed to {near_miss}",
                    field.name()
                );
            }
        }
        // Twenty-four refused documents inserted nothing.
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
        // And the exact names still bind 1..=8 after the failures.
        let router = NoiseRouter::from_json(DISTINCT_JSON, &mut registry).unwrap();
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (i, field) in RouterField::ALL.iter().enumerate() {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [0, 0, 0])
                    .unwrap(),
                (i + 1) as f32,
                "{}",
                field.name()
            );
        }
    }

    #[test]
    fn duplicate_roots_reuse_first_sampler_and_distinct_roots_stay_separate() {
        // Regression guard for duplicate-root reuse in `compile_first`:
        // temperature, depth and final_density bind the one shared
        // cache root, the other five fields distinct constants. The
        // duplicates must receive the identical `Arc` (the shared
        // cache namespace depends on it), the earlier-ID scan must
        // not alias a distinct field onto it, and every field must
        // still sample its own value in declaration order.
        let mut registry = DensityRegistry::from_json(
            &BTreeMap::new(),
            &BTreeMap::from([(
                "minecraft:shared".into(),
                r#"{"type":"cache","input":{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":1}}"#.into(),
            )]),
        )
        .unwrap();
        let router = NoiseRouter::from_json(
            r#"{"temperature":"minecraft:shared","vegetation":2,"continents":3,
                "erosion":4,"depth":"minecraft:shared","ridges":6,
                "chunk_surface_level":7,"final_density":"minecraft:shared"}"#,
            &mut registry,
        )
        .unwrap();
        // Precondition: the duplicates really are one root ID and a
        // distinct field is not, so the scan has both cases to decide.
        assert_eq!(
            router.function(RouterField::Temperature),
            router.function(RouterField::Depth)
        );
        assert_eq!(
            router.function(RouterField::Temperature),
            router.function(RouterField::FinalDensity)
        );
        assert_ne!(
            router.function(RouterField::Temperature),
            router.function(RouterField::Vegetation)
        );
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        assert_eq!(compiler.cache_count(), 1);
        for field in [RouterField::Depth, RouterField::FinalDensity] {
            assert!(
                Arc::ptr_eq(samplers.get(RouterField::Temperature), samplers.get(field)),
                "{}",
                field.name()
            );
        }
        for field in [
            RouterField::Vegetation,
            RouterField::Continents,
            RouterField::Erosion,
            RouterField::Ridges,
            RouterField::ChunkSurfaceLevel,
        ] {
            assert!(
                !Arc::ptr_eq(samplers.get(RouterField::Temperature), samplers.get(field)),
                "{}",
                field.name()
            );
        }
        // The shared gradient at x=4 is -0.5 wherever it is bound;
        // the constants keep their own values between the duplicates.
        let mut context = SamplerContext::cached();
        for (field, expected) in RouterField::ALL
            .iter()
            .zip([-0.5, 2.0, 3.0, 4.0, -0.5, 6.0, 7.0, -0.5])
        {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [4, 99, -32])
                    .unwrap(),
                expected,
                "{}",
                field.name()
            );
        }
        // Climate-only compile crosses the same duplicate pair
        // (temperature/depth): quart x=1 is block x=4, so both axes
        // quantize the shared -0.5 to -5000, in axis order, and no
        // second cache is created for the repeat.
        assert_eq!(
            router
                .compile_climate(&mut compiler)
                .unwrap()
                .sample(&mut context, [1, 0, 0])
                .unwrap()
                .parameters(),
            [-5_000, 20_000, 30_000, 40_000, -5_000, 60_000, 0]
        );
        assert_eq!(compiler.cache_count(), 1);
    }

    #[test]
    fn byte_identical_roots_decode_once_and_bindings_stay_in_place() {
        // Regression guard for decode-side duplicate removal: the
        // gradient tree binds temperature and final_density
        // byte-for-byte (decoded once) and depth with different
        // whitespace (not merged here, still one graph node), while
        // the constants interleave a second duplicate pair
        // (vegetation/erosion). Every field must keep its own
        // binding — a mapping slip would permute the samples — and
        // equal roots must share one function ID, distinct roots
        // never alias.
        let gradient = r#"{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":1}"#;
        let json = format!(
            r#"{{"temperature":{gradient},"vegetation":2,"continents":3,
                "erosion":2,"depth":{{ "type" : "gradient" , "axis" : "x" ,
                "from_coordinate" : 0 , "to_coordinate" : 16 ,
                "from_value" : -1 , "to_value" : 1 }},"ridges":6,
                "chunk_surface_level":7,"final_density":{gradient}}}"#
        );
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(&json, &mut registry).unwrap();
        for field in [RouterField::Depth, RouterField::FinalDensity] {
            assert_eq!(
                router.function(RouterField::Temperature),
                router.function(field),
                "{}",
                field.name()
            );
        }
        assert_eq!(
            router.function(RouterField::Vegetation),
            router.function(RouterField::Erosion)
        );
        for field in [
            RouterField::Vegetation,
            RouterField::Continents,
            RouterField::Ridges,
            RouterField::ChunkSurfaceLevel,
        ] {
            assert_ne!(
                router.function(RouterField::Temperature),
                router.function(field),
                "{}",
                field.name()
            );
        }
        assert_ne!(
            router.function(RouterField::Vegetation),
            router.function(RouterField::Continents)
        );
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (field, expected) in RouterField::ALL
            .iter()
            .zip([-0.5, 2.0, 3.0, 2.0, -0.5, 6.0, 7.0, -0.5])
        {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [4, 99, -32])
                    .unwrap(),
                expected,
                "{}",
                field.name()
            );
        }
        // An invalid root repeated byte-for-byte still fails the
        // whole router atomically: decoding it once instead of per
        // binding must not let the valid roots in.
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(123.0))
            .unwrap();
        assert!(
            NoiseRouter::from_json(
                r#"{"temperature":{"type":"missing"},"vegetation":2,
                    "continents":3,"erosion":4,"depth":5,"ridges":6,
                    "chunk_surface_level":7,
                    "final_density":{"type":"missing"}}"#,
                &mut registry,
            )
            .is_err()
        );
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
    }

    #[test]
    fn inline_accessors_keep_field_identity_and_sampler_identity() {
        // Regression guard for the `#[inline]` accessors: inlining
        // must not change which root or sampler a field resolves to.
        // `function` is stable per field and distinct across the
        // distinct roots, and repeated `get` hands back the very
        // same held `Arc` (same reference, same allocation) — never
        // a clone-of-a-rebuild that would split the shared cache
        // namespace — while distinct fields never alias one sampler.
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(DISTINCT_JSON, &mut registry).unwrap();
        for (i, field) in RouterField::ALL.iter().enumerate() {
            assert_eq!(router.function(*field), router.function(*field));
            for other in &RouterField::ALL[i + 1..] {
                assert_ne!(router.function(*field), router.function(*other));
            }
        }
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (i, field) in RouterField::ALL.iter().enumerate() {
            assert!(
                std::ptr::eq(samplers.get(*field), samplers.get(*field)),
                "{}",
                field.name()
            );
            for other in &RouterField::ALL[i + 1..] {
                assert!(
                    !Arc::ptr_eq(samplers.get(*field), samplers.get(*other)),
                    "{} vs {}",
                    field.name(),
                    other.name()
                );
            }
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [0, 0, 0])
                    .unwrap(),
                (i + 1) as f32,
                "{}",
                field.name()
            );
        }
    }

    #[test]
    fn inline_climate_sampler_clones_held_samplers_without_disturbing_them() {
        // Regression guard for the `#[inline]` on `climate_sampler`:
        // repeated calls must keep binding exactly the first six held
        // samplers in declaration order (parameters 10000..=60000 for
        // the distinct constants), and cloning them out must neither
        // replace nor alias the samplers `get` hands back — a rebuild
        // or a permuted clone would split the shared cache namespace
        // or swap a climate axis.
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(DISTINCT_JSON, &mut registry).unwrap();
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let caches = compiler.cache_count();
        let held: Vec<*const dyn DensitySampler> = RouterField::ALL
            .iter()
            .map(|field| Arc::as_ptr(samplers.get(*field)))
            .collect();
        let mut context = SamplerContext::cached();
        for _ in 0..2 {
            assert_eq!(
                samplers
                    .climate_sampler()
                    .sample(&mut context, [0, 0, 0])
                    .unwrap()
                    .parameters(),
                [10_000, 20_000, 30_000, 40_000, 50_000, 60_000, 0]
            );
        }
        for (field, ptr) in RouterField::ALL.iter().zip(&held) {
            assert!(
                std::ptr::eq(Arc::as_ptr(samplers.get(*field)), *ptr),
                "{}",
                field.name()
            );
        }
        assert_eq!(compiler.cache_count(), caches);
    }

    #[test]
    fn fingerprint_prefilter_never_merges_distinct_roots() {
        // Regression guard for the sampled-fingerprint pre-filter in
        // the duplicate scan: the fingerprint may only prove roots
        // differ, never that they are equal. `outside` differs from
        // `base` in one byte between the sampled windows, so their
        // fingerprints collide and only the exact comparison keeps
        // them apart; `inside` differs in the last sampled window,
        // so its fingerprint alone separates it. An exact repeat of
        // `base` and a repeated small constant (no fingerprint)
        // must still merge onto one root each.
        let gradient = r#"{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":1}"#;
        // Padded past the scan's 256-byte fingerprint gate with
        // leading whitespace (inert JSON), so the scan really
        // consults the fingerprint for these roots instead of
        // comparing them directly; the differing constants stay
        // where the assertions below need them, `from_value`
        // between the sampled windows and `to_value` inside the
        // last one.
        let pad = |tree: &str| format!("{{{}{}", " ".repeat(200), &tree[1..]);
        let base = pad(gradient);
        let outside = pad(&gradient.replace(r#""from_value":-1"#, r#""from_value":-3"#));
        let inside = pad(&gradient.replace(r#""to_value":1"#, r#""to_value":2"#));
        assert!(base.len() >= 256);
        assert_eq!(base.len(), outside.len());
        assert_eq!(base.len(), inside.len());
        assert_ne!(base, outside);
        assert_eq!(root_fingerprint(&base), root_fingerprint(&outside));
        assert_ne!(root_fingerprint(&base), root_fingerprint(&inside));
        assert_eq!(root_fingerprint("minecraft:shared"), None);
        let json = format!(
            r#"{{"temperature":{base},"vegetation":{outside},"continents":{base},
                "erosion":{inside},"depth":5,"ridges":5,
                "chunk_surface_level":7,"final_density":{base}}}"#
        );
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(&json, &mut registry).unwrap();
        for field in [RouterField::Continents, RouterField::FinalDensity] {
            assert_eq!(
                router.function(RouterField::Temperature),
                router.function(field),
                "{}",
                field.name()
            );
        }
        assert_eq!(
            router.function(RouterField::Depth),
            router.function(RouterField::Ridges)
        );
        for field in [RouterField::Vegetation, RouterField::Erosion] {
            assert_ne!(
                router.function(RouterField::Temperature),
                router.function(field),
                "{}",
                field.name()
            );
        }
        assert_ne!(
            router.function(RouterField::Vegetation),
            router.function(RouterField::Erosion)
        );
        // Each binding samples its own tree at x=4: base -0.5,
        // outside (from -3) -2, inside (to 2) -0.25, constants
        // untouched between the repeats.
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (field, expected) in RouterField::ALL
            .iter()
            .zip([-0.5, -2.0, -0.5, -0.25, 5.0, 5.0, 7.0, -0.5])
        {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [4, 99, -32])
                    .unwrap(),
                expected,
                "{}",
                field.name()
            );
        }
    }

    #[test]
    fn length_first_scan_separates_distinct_lengths_and_still_merges_late_duplicate() {
        // Regression guard for the length-first, lazy-fingerprint
        // duplicate scan: roots of distinct lengths must be
        // separated by length alone (never merged, never aliased),
        // small roots of distinct lengths likewise, and a
        // byte-identical repeat arriving last — the first
        // same-length large pair in the document, so the first
        // fingerprint either root is asked for — must still merge
        // onto the first binding instead of decoding again or
        // binding to a different-length neighbour.
        let gradient = |from_value: i32| {
            format!(
                r#"{{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":{from_value},"to_value":1}}"#
            )
        };
        let base = gradient(-1);
        let longer = gradient(-10);
        let longest = gradient(-100);
        // Precondition: the three trees really do differ in length,
        // so only the final repeat shares a length with an earlier
        // large root.
        assert_ne!(base.len(), longer.len());
        assert_ne!(base.len(), longest.len());
        assert_ne!(longer.len(), longest.len());
        let json = format!(
            r#"{{"temperature":{base},"vegetation":{longer},"continents":3,
                "erosion":{longest},"depth":5,"ridges":55,
                "chunk_surface_level":777,"final_density":{base}}}"#
        );
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(&json, &mut registry).unwrap();
        assert_eq!(
            router.function(RouterField::Temperature),
            router.function(RouterField::FinalDensity)
        );
        // Distinct-length neighbours are not aliased to each other,
        // including the small constants 3/5/55/777; the one merged
        // pair is temperature/final_density.
        for (i, field) in RouterField::ALL.iter().enumerate() {
            for other in &RouterField::ALL[i + 1..] {
                if (*field, *other) == (RouterField::Temperature, RouterField::FinalDensity) {
                    continue;
                }
                assert_ne!(
                    router.function(*field),
                    router.function(*other),
                    "{} vs {}",
                    field.name(),
                    other.name()
                );
            }
        }
        // Each binding samples its own root at x=4: the gradients
        // interpolate from_value..1 over 0..16, so -1 -> -0.5,
        // -10 -> -7.25 and -100 -> -74.75; the repeat samples the
        // first tree again, constants untouched between them.
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (field, expected) in RouterField::ALL
            .iter()
            .zip([-0.5, -7.25, 3.0, -74.75, 5.0, 55.0, 777.0, -0.5])
        {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [4, 99, -32])
                    .unwrap(),
                expected,
                "{}",
                field.name()
            );
        }
    }

    #[test]
    fn fingerprint_gate_boundary_roots_bind_exactly() {
        // Regression guard for the scan's 256-byte fingerprint
        // gate: roots just under it compare directly, roots at or
        // over it go through the sampled pre-filter, and neither
        // side may merge a distinct root or split an exact repeat.
        // Each length class binds a `to_value` 1 tree, its
        // same-length `to_value` 2 twin (differing only in the
        // last bytes), and — where a field remains — an exact
        // repeat of the first. Whitespace padding sets the exact
        // length without changing the tree, so the three length
        // classes of one `to_value` still decode to one graph
        // node through the loader, as whitespace variants always
        // have; only the 1/2 distinction may separate IDs.
        let root = |len: usize, to_value: i32| {
            let tree = format!(
                r#"{{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":{to_value}}}"#
            );
            let padded = format!("{{{}{}", " ".repeat(len - tree.len()), &tree[1..]);
            assert_eq!(padded.len(), len);
            padded
        };
        let json = format!(
            r#"{{"temperature":{},"vegetation":{},"continents":{},
                "erosion":{},"depth":{},"ridges":{},
                "chunk_surface_level":{},"final_density":{}}}"#,
            root(255, 1),
            root(255, 2),
            root(255, 1),
            root(256, 1),
            root(256, 2),
            root(256, 1),
            root(257, 1),
            root(257, 2),
        );
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        let router = NoiseRouter::from_json(&json, &mut registry).unwrap();
        // Exact repeats merge on both sides of the gate.
        assert_eq!(
            router.function(RouterField::Temperature),
            router.function(RouterField::Continents)
        );
        assert_eq!(
            router.function(RouterField::Erosion),
            router.function(RouterField::Ridges)
        );
        // One tree in three lengths is one node; its twin is not,
        // at any of the three lengths.
        for field in [RouterField::Erosion, RouterField::ChunkSurfaceLevel] {
            assert_eq!(
                router.function(RouterField::Temperature),
                router.function(field),
                "{}",
                field.name()
            );
        }
        for field in [
            RouterField::Vegetation,
            RouterField::Depth,
            RouterField::FinalDensity,
        ] {
            assert_ne!(
                router.function(RouterField::Temperature),
                router.function(field),
                "{}",
                field.name()
            );
        }
        // Samples follow the binding, not the length class:
        // `to_value` 1 is -0.5 at x=4, `to_value` 2 is -0.25.
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (field, expected) in RouterField::ALL
            .iter()
            .zip([-0.5, -0.25, -0.5, -0.5, -0.25, -0.5, -0.5, -0.25])
        {
            assert_eq!(
                samplers
                    .get(*field)
                    .sample_value(&mut context, [4, 99, -32])
                    .unwrap(),
                expected,
                "{}",
                field.name()
            );
        }
    }
}

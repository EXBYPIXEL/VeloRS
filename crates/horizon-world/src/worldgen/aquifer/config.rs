//! The six density roots in the 26.3 aquifer configuration.
//!
//! Horizon copy first: field order, atomic decode into the caller's
//! registry graph, and compiler binding order are Horizon's. Bedrock
//! 1.21.50 harmonization lives at this boundary only: its four aquifer
//! roots use `*_noise` names and it has no `exclusion`/`surface_level`
//! roots, so [`AquiferConfig::from_bedrock_json`] accepts the Bedrock
//! spellings and supplies constant-zero roots for the two absent fields
//! (the production caller replaces `surface_level` with its preliminary
//! surface sampler). No second field table exists outside this module.
use super::super::{DecodeError, Object, density::DensityRegistry, required};
use horizon_core::density::{
    DensitySampler,
    graph::{CompileError, DensityCompiler, FunctionId},
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum AquiferField {
    Barrier,
    Floodedness,
    Spread,
    Lava,
    Exclusion,
    SurfaceLevel,
}
impl AquiferField {
    pub const ALL: [Self; 6] = [
        Self::Barrier,
        Self::Floodedness,
        Self::Spread,
        Self::Lava,
        Self::Exclusion,
        Self::SurfaceLevel,
    ];
    pub const fn name(self) -> &'static str {
        match self {
            Self::Barrier => "barrier",
            Self::Floodedness => "fluid_level_floodedness",
            Self::Spread => "fluid_level_spread",
            Self::Lava => "lava",
            Self::Exclusion => "exclusion",
            Self::SurfaceLevel => "surface_level",
        }
    }
    /// The Bedrock 1.21.50 spelling, for the four roots that exist
    /// there; `exclusion` and `surface_level` are newer Horizon roots
    /// with no Bedrock counterpart.
    pub const fn bedrock_name(self) -> Option<&'static str> {
        match self {
            Self::Barrier => Some("barrier_noise"),
            Self::Floodedness => Some("fluid_level_floodedness_noise"),
            Self::Spread => Some("fluid_level_spread_noise"),
            Self::Lava => Some("lava_noise"),
            Self::Exclusion | Self::SurfaceLevel => None,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct AquiferConfig {
    functions: [FunctionId; 6],
}
impl AquiferConfig {
    /// Decode all roots atomically into the caller's registry graph.
    pub fn from_json(json: &str, registry: &mut DensityRegistry) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let inputs = AquiferField::ALL
            .iter()
            .map(|f| required(&object, f.name()).map(|v| v.get()))
            .collect::<Result<Vec<_>, _>>()?;
        let functions = registry
            .decode_functions(&inputs)?
            .try_into()
            .map_err(|_| DecodeError::Field("aquifer field count"))?;
        Ok(Self { functions })
    }
    /// Decode the Bedrock 1.21.50 form: the four `*_noise` roots
    /// (Horizon spellings also accepted, but not both spellings of one
    /// root), with `exclusion`/`surface_level` optional and defaulting
    /// to constant zero. A UTF-8 BOM from a Windows/Android-authored
    /// pack file is stripped. Decode stays atomic: all six roots go
    /// through one `decode_functions` call, so a bad root publishes
    /// nothing into the registry graph.
    pub fn from_bedrock_json(
        json: &str,
        registry: &mut DensityRegistry,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        let mut inputs = Vec::with_capacity(AquiferField::ALL.len());
        for field in AquiferField::ALL {
            let horizon = object.get(field.name());
            let bedrock = field.bedrock_name().and_then(|name| object.get(name));
            let value = match (horizon, bedrock) {
                (Some(_), Some(_)) => return Err(DecodeError::Field(field.name())),
                (Some(value), None) | (None, Some(value)) => value.get(),
                (None, None) => match field {
                    // Absent in Bedrock 1.21.50; constant zero, exactly
                    // what the production caller bound by hand before.
                    AquiferField::Exclusion | AquiferField::SurfaceLevel => "0",
                    _ => return Err(DecodeError::Field(field.name())),
                },
            };
            inputs.push(value);
        }
        let functions = registry
            .decode_functions(&inputs)?
            .try_into()
            .map_err(|_| DecodeError::Field("aquifer field count"))?;
        Ok(Self { functions })
    }
    pub fn function(self, field: AquiferField) -> FunctionId {
        self.functions[field as usize]
    }
    /// Preserve vanilla's binding order and the shared compiler cache namespace.
    pub fn compile(self, compiler: &mut DensityCompiler) -> Result<AquiferSamplers, CompileError> {
        let samplers = self
            .functions
            .iter()
            .map(|id| compiler.get_sampler(*id))
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
            .expect("six aquifer roots");
        Ok(AquiferSamplers { samplers })
    }
}
#[derive(Clone, Debug)]
pub struct AquiferSamplers {
    samplers: [Arc<dyn DensitySampler>; 6],
}
impl AquiferSamplers {
    /// Bind already compiled roots in AquiferField::ALL order.
    pub fn new(samplers: [Arc<dyn DensitySampler>; 6]) -> Self {
        Self { samplers }
    }
    pub fn get(&self, field: AquiferField) -> &Arc<dyn DensitySampler> {
        &self.samplers[field as usize]
    }
    /// Replace one bound root, keeping the other five. Bedrock's
    /// production path uses this for `surface_level`: the decoded
    /// constant-zero placeholder is swapped for the preliminary
    /// surface sampler without rebuilding the whole table by hand.
    pub fn with_replaced(
        mut self,
        field: AquiferField,
        sampler: Arc<dyn DensitySampler>,
    ) -> Self {
        self.samplers[field as usize] = sampler;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::density::{SamplerContext, graph::GraphNode};
    use std::collections::BTreeMap;
    #[test]
    fn bindings_share_named_cache_and_failed_decode_is_atomic() {
        let mut registry = DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::from([("minecraft:shared".into(), r#"{"type":"cache","input":{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":0,"to_value":1}}"#.into())])).unwrap();
        let roots: BTreeMap<_, _> = AquiferField::ALL
            .iter()
            .map(|f| (f.name(), "minecraft:shared"))
            .collect();
        let json = serde_json::to_string(&roots).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(GraphNode::Constant(123.))
            .unwrap();
        let invalid = json
            .replace("\"barrier\":\"minecraft:shared\"", "\"barrier\":123")
            .replace(
                "\"surface_level\":\"minecraft:shared\"",
                "\"surface_level\":{}",
            );
        assert!(AquiferConfig::from_json(&invalid, &mut registry).is_err());
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
        let config = AquiferConfig::from_json(&json, &mut registry).unwrap();
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = config.compile(&mut compiler).unwrap();
        assert_eq!(compiler.cache_count(), 1);
        let mut context = SamplerContext::cached();
        for field in AquiferField::ALL {
            assert_eq!(
                samplers
                    .get(field)
                    .sample_value(&mut context, [4, -54, 0])
                    .unwrap(),
                0.25
            );
        }
    }
    #[test]
    fn bedrock_form_defaults_absent_roots_and_rejects_duplicate_spellings() {
        let mut registry =
            DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        // Four Bedrock `*_noise` roots, BOM, no exclusion/surface_level.
        let json = "\u{feff}{\"barrier_noise\":1,\"fluid_level_floodedness_noise\":2,\
                    \"fluid_level_spread_noise\":3,\"lava_noise\":4}";
        let config = AquiferConfig::from_bedrock_json(json, &mut registry).unwrap();
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = config.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        for (field, expected) in [
            (AquiferField::Barrier, 1.0),
            (AquiferField::Floodedness, 2.0),
            (AquiferField::Spread, 3.0),
            (AquiferField::Lava, 4.0),
            (AquiferField::Exclusion, 0.0),
            (AquiferField::SurfaceLevel, 0.0),
        ] {
            assert_eq!(
                samplers
                    .get(field)
                    .sample_value(&mut context, [0, 0, 0])
                    .unwrap(),
                expected,
                "{}",
                field.name()
            );
        }
        // Both spellings of one root, and a missing Bedrock root, fail.
        let mut registry =
            DensityRegistry::from_json(&BTreeMap::new(), &BTreeMap::new()).unwrap();
        assert!(AquiferConfig::from_bedrock_json(
            "{\"barrier\":1,\"barrier_noise\":1,\"fluid_level_floodedness\":2,\
             \"fluid_level_spread\":3,\"lava\":4}",
            &mut registry
        )
        .is_err());
        assert!(AquiferConfig::from_bedrock_json(
            "{\"barrier_noise\":1,\"fluid_level_floodedness_noise\":2,\
             \"fluid_level_spread_noise\":3}",
            &mut registry
        )
        .is_err());
    }
}

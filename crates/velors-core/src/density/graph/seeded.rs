use super::*;
use crate::{
    noise::NormalNoise,
    random::{
        LegacyPositionalRandom, LegacyRandom, PositionalRandom, RandomSource,
        XoroshiroPositionalRandom, XoroshiroRandom,
    },
};
use std::sync::Mutex;

#[derive(Debug)]
enum Factory {
    Legacy(LegacyPositionalRandom),
    Xoroshiro(XoroshiroPositionalRandom),
}
impl Factory {
    /// Vanilla `positionalRandom.fromHashOf(name)` feeding
    /// `NormalNoise.create`, whichever algorithm the settings selected.
    fn create_noise(&self, entry: &NoiseEntry) -> Result<Arc<dyn Noise>, CompileError> {
        Ok(match self {
            Factory::Legacy(factory) => Arc::new(
                entry
                    .definition
                    .create(&mut factory.from_hash_of(&entry.name))?,
            ),
            Factory::Xoroshiro(factory) => Arc::new(
                entry
                    .definition
                    .create(&mut factory.from_hash_of(&entry.name))?,
            ),
        })
    }
}

/// The seed-dependent portion of vanilla's RandomState compile context.
#[derive(Debug)]
pub(super) struct SeededContext {
    seed: i64,
    factory: Factory,
    instances: Mutex<HashMap<NoiseId, Arc<dyn Noise>>>,
}
impl SeededContext {
    pub(super) fn seed(&self) -> i64 {
        self.seed
    }
    pub(super) fn end_islands(&self) -> Arc<dyn DensitySampler> {
        Arc::new(EndIslandSampler::new(self.seed))
    }
    pub(super) fn new(seed: i64, legacy: bool) -> Self {
        let factory = if legacy {
            Factory::Legacy(LegacyRandom::new(seed).fork_positional())
        } else {
            Factory::Xoroshiro(XoroshiroRandom::new(seed).fork_positional())
        };
        Self {
            seed,
            factory,
            instances: Mutex::new(HashMap::new()),
        }
    }
    pub(super) fn noise(
        &self,
        graph: &DensityGraph,
        id: NoiseId,
    ) -> Result<Arc<dyn Noise>, CompileError> {
        let entry = graph.noise_entry(id)?;
        // Nether biome compatibility samplers are recreated on every lookup;
        // vanilla bypasses its normal named-noise instance map for these keys.
        let legacy_offset = match entry.name.as_str() {
            "minecraft:nether/temperature" => Some(0),
            "minecraft:nether/vegetation" => Some(1),
            _ => None,
        };
        if let Some(offset) = legacy_offset {
            return Ok(Arc::new(entry.definition.create_for_legacy_nether_biome(
                &mut LegacyRandom::new(self.seed.wrapping_add(offset)),
            )?));
        }
        let mut instances = self
            .instances
            .lock()
            .map_err(|_| CompileError::PoisonedNoiseCache)?;
        if let Some(noise) = instances.get(&id) {
            return Ok(noise.clone());
        }
        // Vanilla `noiseInstances.computeIfAbsent`: a failed creation is
        // not cached, so the insert happens only after `create` succeeds.
        let noise = self.factory.create_noise(entry)?;
        instances.insert(id, noise.clone());
        Ok(noise)
    }
    /// Vanilla's sampler visitor reseeding `old_blended_noise`: legacy
    /// settings (nether/end) draw straight from `LegacyRandomSource(seed)`
    /// for pre-1.18 terrain continuity, modern settings from the positional
    /// factory hashed by `minecraft:terrain`. A fresh sampler is built on
    /// every visit, exactly as vanilla rebuilds the density function.
    pub(super) fn blended(
        &self,
        definition: BlendedNoise,
    ) -> Result<Arc<dyn DensitySampler>, CompileError> {
        Ok(match &self.factory {
            Factory::Legacy(_) => Arc::new(definition.compile(&mut LegacyRandom::new(self.seed))?),
            Factory::Xoroshiro(factory) => {
                Arc::new(definition.compile(&mut factory.from_hash_of("minecraft:terrain"))?)
            }
        })
    }
}

#[derive(Clone, Debug)]
pub(super) struct NoiseEntry {
    pub(super) name: String,
    pub(super) definition: NormalNoise,
}

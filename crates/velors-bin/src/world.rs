//! World bring-up for the server binary: directory layout (`worlds/<name>`,
//! pmmp-style), seed resolution from config, and the autosave task.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use velors_config::VelorsConfig;
use velors_world::{GenerationOptions, World};

use crate::network::SharedWorld;

/// Opens (creating on first run) the default world from config.
pub fn open(config: &VelorsConfig) -> anyhow::Result<SharedWorld> {
    let name = &config.world.name;
    let dir = worlds_root().join(name);
    let seed = resolve_seed(&config.world.seed);
    let options = generation_options(config);

    let world = World::open(&dir, name, seed, &options)
        .map_err(|e| anyhow::anyhow!("cannot open world \"{name}\" at {}: {e}", dir.display()))?;
    tracing::info!(
        "world \"{}\" ready at {} (generator \"{}\", seed {})",
        world.level_dat().name(),
        dir.display(),
        options.generator,
        world.level_dat().seed(),
    );
    Ok(Arc::new(tokio::sync::Mutex::new(world)))
}

/// Maps `[world.generation]` config onto the world-storage options. When
/// generation is disabled, missing chunks load as ephemeral void (lobby
/// servers), regardless of the configured generator id.
fn generation_options(config: &VelorsConfig) -> GenerationOptions {
    let generation = &config.world.generation;
    GenerationOptions {
        enabled: generation.enabled,
        generator: generation.generator.clone(),
        caves: generation.caves,
        ores: generation.ores,
        structures: generation.structures,
    }
}

/// Starts the periodic autosave task when `[world.autosave]` enables it.
pub fn spawn_autosave(config: &VelorsConfig, world: SharedWorld) {
    let autosave = &config.world.autosave;
    if !autosave.enabled || autosave.interval_secs == 0 {
        return;
    }
    let interval = Duration::from_secs(autosave.interval_secs);
    tokio::spawn(async move {
        let mut timer = tokio::time::interval(interval);
        timer.tick().await; // first tick fires immediately; skip it
        loop {
            timer.tick().await;
            let result = world.lock().await.save();
            match result {
                Ok(0) => {}
                Ok(chunks) => tracing::debug!("autosave: {chunks} chunks written"),
                Err(e) => tracing::error!("autosave failed: {e}"),
            }
        }
    });
}

fn worlds_root() -> PathBuf {
    PathBuf::from("worlds")
}

/// Maps the config `world.seed` string to a numeric seed: empty = random
/// (time-derived), numeric strings parse directly, anything else hashes
/// (FNV-1a, stable across runs) — mirroring how pmmp accepts text seeds.
fn resolve_seed(configured: &str) -> i64 {
    let trimmed = configured.trim();
    if trimmed.is_empty() {
        return std::time::UNIX_EPOCH.elapsed().map_or(1, |d| {
            i64::try_from(d.as_nanos() & 0x7FFF_FFFF_FFFF_FFFF).unwrap_or(1)
        });
    }
    if let Ok(seed) = trimmed.parse::<i64>() {
        return seed;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in trimmed.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash.cast_signed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_seeds_parse_directly() {
        assert_eq!(resolve_seed("12345"), 12_345);
        assert_eq!(resolve_seed("-7"), -7);
        assert_eq!(resolve_seed("  42  "), 42);
    }

    #[test]
    fn text_seeds_hash_deterministically() {
        assert_eq!(resolve_seed("velors"), resolve_seed("velors"));
        assert_ne!(resolve_seed("velors"), resolve_seed("other"));
    }
}
